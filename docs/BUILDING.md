# Building and testing DiscoveryOS

Everything here is for people who want to build the ISO themselves or work on the code. To simply use DiscoveryOS, download it from the [latest release](https://github.com/myopic-menace/discoveryos/releases/latest).

## Build the ISO

    bash build.sh

That is the whole procedure. It runs an Arch Linux container with podman
or docker on any Linux, DiscoveryOS included, so your own packages are never
touched (it asks for your password, because building a system image needs
root). It needs about 20 GB
free and takes 30 to 60 minutes the first time; later builds reuse downloads.
The ISO lands in `out/`.

While it runs, the bottom of the terminal shows the current step out of 6, a
progress bar, the time so far and about how long is left (the estimate learns
from earlier builds). Every line of detail goes to a log in
`~/Downloads/discovery-reports/`; if the build stops, it names the step and
shows the end of that log. Without a terminal (GitHub Actions, or output sent
to a file) every line is printed as before, with timed step headings.
`DISCOVERY_BUILD_DETAIL=1` prints every line in a terminal too.

Packages are always the exact versions of the dated archive. Because the
archive is slow, each file is first asked for at a regular Arch mirror
(`DISCOVERY_FAST_MIRROR`, default `https://geo.mirror.pkgbuild.com`; set it
empty to use only the archive).
Installed computers do the same from build 5.46 (a `CacheServer` line in
`/etc/pacman.d/mirrorlist`; `/etc/discovery/fast-mirror` holds another mirror
or `off`).

`bash build.sh 2026-12-01` builds from one particular day's packages.

## Try it in a virtual machine

DiscoveryOS starts in UEFI mode only. A screen that says "SeaBIOS" and "No
bootable device" means the machine is in legacy BIOS mode.

1. GNOME Boxes: new machine from the ISO. On the "Review and Create" page,
   choose **Customize** and switch **Firmware** to **UEFI**. This cannot be
   changed after the machine is created, so a machine that showed SeaBIOS has
   to be deleted and made again. Give it 4 GB of memory and a 40 GB disk.
   On a real computer, turn **Secure Boot off** in the firmware settings
   first; the boot loader is not signed yet.
2. The desktop opens with the installer on top. Install, restart, sign in.
3. In a terminal: `discovery doctor` checks the installation, `discovery`
   lists the system versions.

If anything fails, these files say why:

| When | File |
| --- | --- |
| The installer stopped | `/var/log/discovery-install.log` in the USB session |
| After installing | `/var/log/discovery/install.log` |
| Updates, going back, app set-up | `/var/log/discovery/discovery.log` |

## Tests

<<<<<<< HEAD
`tests/vm/run.py` installs DiscoveryOS from the real ISO in a virtual computer (QEMU with UEFI firmware) and puts it through what can happen to a real one: installs with and without the internet, over a broken install, updates, updates that don't start, power cuts at random moments, a full drive, backups to USB drives (`backups`), a backup brought back on a clean computer with every file compared (`bring-back`), the recovery menu, Repair mode, Secure Boot with a PIN, older releases upgraded by their own `discovery upgrade` (`released-5.92`), what is written to the drive when left alone (`wear`) and by background work, a crash and the weekly update (`wear-work`), Local AI using the computer with the real screen, mouse and keyboard (`computer`: only the model is a stand-in, `tests/vm/fake_model.py`), what the system and its own apps cost (`weight`: start-up, opening windows, memory and processor time when left alone, the last release beside this build; lines marked `WEIGHT`), and see-through windows minimized with a graphics card and without one (`minimize`; it draws its graphics card on a screen, so run it under `xvfb-run`). `tests/vm/comeback.py` is about a computer that always comes back: an older release brought to this build, back again and forward (`old-5.89`), the internet or the power going while packages come in (`net-drops`, `package-cuts`), a drive that fills up meanwhile (`full-packages`), versions that fail without a word (`silent-hang`, `silent-kernel`, `silent-image`, `silent-drivers`) or whose desktop falls shut (`bad-session`), a damaged record of versions (`damaged-record`), and a drive damaged by a power cut, put right from the stick (`damaged-drive`), also by mouse (`repair-hands`; it reads the screen with `tesseract`). `tests/vm/first_day.py` is a new person's first day by screen, mouse and keyboard, with the words on the screen read by tesseract: the stick, the installer, the tour, the browser, a letter and an update (`newcomer`), with the least memory and room the website asks for, offline first and the stick pulled out (`newcomer-small`), beside Windows (`newcomer-windows`), from an older release (`newcomer-update-5.175`), and sticks that don't start (`stick-trouble`). `tests/vm/stress.py` has the long ones: power cuts at any moment while Local AI chats, downloads or moves models, or the computer starts (`ai-cuts`, `ai-downloads`, `ai-moves`, `start-cuts`), or while settings, programs, backups and versions change (`sys-cuts`), a full drive (`ai-full`), killed programs and full memory (`ai-crashes`), and hours of chatting or computer control with an eye on memory (`ai-long`, `ai-hands`). They go on for 40 minutes, or as long as asked (`ai-long@240`); every answer that had arrived has to be there whole at the end. GitHub runs all of it each Sunday, and all but the long ones on `claude/` branches that touch `tests/vm` ("Virtual computers"). By hand it needs `qemu-system-x86`, `ovmf` and `swtpm`, a downloaded ISO and an upgrade file:
=======
`tests/vm/run.py` installs DiscoveryOS from the real ISO in a virtual computer (QEMU with UEFI firmware) and puts it through what can happen to a real one: installs with and without the internet, over a broken install, updates, updates that don't start, power cuts at random moments, a full drive, backups to USB drives (`backups`), a backup brought back on a clean computer with every file compared (`bring-back`), the recovery menu, Repair mode, Secure Boot with a PIN, older releases upgraded by their own `discovery upgrade` (`released-5.92`), what is written to the drive when left alone (`wear`) and by background work, a crash and the weekly update (`wear-work`), Local AI using the computer with the real screen, mouse and keyboard (`computer`: only the model is a stand-in, `tests/vm/fake_model.py`), and see-through windows minimized with a graphics card and without one (`minimize`; it draws its graphics card on a screen, so run it under `xvfb-run`). `tests/vm/comeback.py` is about a computer that always comes back: an older release brought to this build, back again and forward (`old-5.89`), the internet or the power going while packages come in (`net-drops`, `package-cuts`), a drive that fills up meanwhile (`full-packages`), the computer switched off or asleep meanwhile (`left-midway`, `asleep-midway`), no room on the startup partition and an empty clock battery (`little-things`), versions that fail without a word (`silent-hang`, `silent-kernel`, `silent-image`, `silent-drivers`) or whose desktop falls shut (`bad-session`), a damaged record of versions (`damaged-record`), and a drive damaged by a power cut, put right from the stick (`damaged-drive`), also by mouse (`repair-hands`; it reads the screen with `tesseract`). `tests/vm/first_day.py` is a new person's first day by screen, mouse and keyboard, with the words on the screen read by tesseract: the stick, the installer, the tour, the browser, a letter and an update (`newcomer`), with the least memory and room the website asks for, offline first and the stick pulled out (`newcomer-small`), beside Windows (`newcomer-windows`), from an older release (`newcomer-update-5.175`), and sticks that don't start (`stick-trouble`). `tests/vm/stress.py` has the long ones: power cuts at any moment while Local AI chats, downloads or moves models, or the computer starts (`ai-cuts`, `ai-downloads`, `ai-moves`, `start-cuts`), or while settings, programs, backups and versions change (`sys-cuts`), a full drive (`ai-full`), killed programs and full memory (`ai-crashes`), and hours of chatting or computer control with an eye on memory (`ai-long`, `ai-hands`). They go on for 40 minutes, or as long as asked (`ai-long@240`); every answer that had arrived has to be there whole at the end. GitHub runs all of it each Sunday, and all but the long ones on `claude/` branches that touch `tests/vm` ("Virtual computers"). By hand it needs `qemu-system-x86`, `ovmf` and `swtpm`, a downloaded ISO and an upgrade file:
>>>>>>> 92d703a8 (Tests: asleep during an update, on its own)

    bash tools/make-upgrade.sh
    python3 tests/vm/run.py --iso discovery-os.iso --upgrade out/discovery-upgrade-build*.tar.gz --installer target/release/discovery-installer upgrade

Leave the last word out to run every situation. Without `/dev/kvm` it works too, but takes hours. Pictures of the screen and the log are left in `/tmp/discovery-vm`.

`tests/disk.sh` divides up drive images the way the installer does on a real drive, including shrinking a real NTFS filesystem (needs `sfdisk`, `sgdisk` and `ntfs-3g`; skipped without them).

    sudo bash tests/run-all.sh

| Test | What it exercises |
| --- | --- |
| `cargo test` | Settings carry-over, version names, boot entries, dates, keyboards, catalog, drive list |
| `tests/versions.sh` | Updates, failed updates, going back, clean-up and file history on a real scratch Btrfs filesystem (the package manager is a stand-in) |
| `tests/power-cut.py` | A power cut, a kill, a drive that refuses or closes, and two commands at once, at every step of the same work |
| `tests/install.sh` | The installer's disk work on scratch devices (pacman, mkinitcpio and bootctl are stand-ins) |
| `tests/defaults.sh` | The script that re-applies defaults after package changes |

## What is in this repository

    build.sh        one command to build the ISO
    crates/
      discovery-core/       versions, updates, settings carry-over, keyboards, catalog
      discovery/            the `discovery` command
      discovery-installer/  the installer window and its disk helper
      ground-control/       Ground Control, made with COSMIC's own toolkit (libcosmic)
      local-ai/             Local AI's window and the one for highlighted words, made the same way
    data/catalog.json       apps and extras offered by the installer
    iso/                    archiso profile: packages, units, defaults, unlock screen
    assets/fonts/           Space Grotesk and Inter (SIL Open Font License)
    tools/make-art.py       draws the wallpaper and unlock-screen pictures
    vendor/                 three crates of iced 0.13 with small fixes (vendor/README.md)
    tests/                  see below

To see the installer, Ground Control or Local AI without building an ISO (needs
Rust, and libxkbcommon with its headers for the last two):

    cargo run -p discovery-installer
    cargo run -p ground-control
    cargo run -p local-ai

Outside a DiscoveryOS USB session it runs as a demonstration and never
touches a drive.

How releases are made and signed: [RELEASING.md](RELEASING.md).
