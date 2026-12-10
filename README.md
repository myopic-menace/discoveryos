# DiscoveryOS

An Arch-based system with the COSMIC desktop, built to be installed once and
kept. Updates are prepared in a copy of the system and switched on at the next
restart, so a running computer is never half-updated, and a version that will
not start is abandoned in favour of the one before it.

This folder builds the ISO. Everything DiscoveryOS adds is written in Rust.

## Get DiscoveryOS

- **Releases:** the GitHub Releases page has each build's upgrade file,
  `SHA256SUMS` and its signature `SHA256SUMS.minisig`.
- **ISO:** on the release, in parts when it is over GitHub's 2 GiB limit (join them with `cat discovery-os-X.Y-x86_64.iso.part* > discovery-os-X.Y-x86_64.iso`).
- **Already running it:** `discovery upgrade` (or **Upgrade now** in Ground
  Control › Updates) downloads the newest release, checks its signature and
  installs it. Offline, download the upgrade file into Downloads and run the
  same command.
- **Check a download** with the public key in `keys/`:
  `minisign -Vm SHA256SUMS -p keys/discovery-os.pub`, then
  `sha256sum -c --ignore-missing SHA256SUMS`.

How a release is made: [docs/RELEASING.md](docs/RELEASING.md).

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

## Try it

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

## Everyday commands

| Command | What it does |
| --- | --- |
| `discovery update` (or `update`) | Prepare an update. Restart to start using it. |
| `discovery` | Show the system versions on this computer. |
| `discovery back` | Go back to the version before this one at the next restart. |
| `discovery history FILE` | List earlier copies of a file in your home folder. |
| `discovery restore FILE` | Bring one back, next to the original. |
| `discovery apps` | Show how the download of picked apps is going. |
| `discovery doctor` | Check that everything is in order. |
| `discovery unlock-screen` | Show or change the startup unlock screen (orbit, horizon, koi). |

`sudo pacman -S name` still installs a package right away. Packages come from
one dated copy of Arch's repositories, so what you add always matches what is
installed. `discovery update` moves that date forward (three days behind the
newest packages by default; `--latest` skips the wait).

## Added in build 5.28

- **Guards against mistakes** (all in `crates/discovery-core/src`): `settings.rs` (copies of /etc from each good start, `discovery undo settings`), `backup.rs` (rsync of /home to a chosen USB or second drive, `discovery backup`), `careful.rs` (the second look before dd, mkfs, wipefs, partition tools, rm -r, chmod -R, chown -R and mv aimed at the system; shell wrappers in `usr/share/discovery/bashrc`, `really` to go ahead), `readonly.rs` (the startup partition is read-only once a start has settled; held open for fwupd by a drop-in, locked again by the last pacman hook), `space.rs` (low-space notice, `discovery space free`, 1 GB reserve) and `drivehealth.rs` (SMART, Btrfs error counters, monthly scrub on mains). A second `HoldPkg` line protects the kernel, systemd, sign-in and drive tools.
- **Android round 2**: ARM translation, clipboard, idle stop, own windows, launchers hidden until picked, Ground Control › Android.
- **Icons**: 29 more app pictures in `tools/icon-extras/coded` and `nebula`, and Nebula's own app launcher.

## Added in build 5.26

- **AUR apps on the system**: catalog apps can carry `aur` (built by `setup::aur_host` as the user `nobody` in `/var/cache/discovery-aur`, installed with `pacman -U`, build tools removed after); Keyboard Configurator (`app/keyboardconfig`) is pre-ticked by the installer when a Launch is found, and Ground Control's Launch row adds it the same way. Apps with `added` come last in setup codes (`Catalog::code_apps`), so older codes still read the same. Stremio added.
- **Shorter app names**: `crates/discovery-core/src/names.rs`, run by `discovery notify`: marked copies of renamed desktop files in `~/.local/share/applications`, remade when the original changes, removed when it goes, never two apps with one name.

## Added in build 5.20

- **Battery, second pass**: `crates/discovery-core/src/display.rs` (`discovery adaptive-refresh on|off`, off by default), last-sleep record in `discovery power` (system-sleep hook), Zen VA-API prefs and a codecs-extra check, `flatpak-auto-update` only on mains (once a day, also on plug-in via `90-discovery-power.rules`), `discovery-setup.timer` stops once nothing is queued, idle PCI runtime PM in `91-discovery-pci-pm.rules` (USB, Thunderbolt, storage, network, GPU and audio left out). Checked by `tests/power.sh`.

## Added in build 5.19

- **Icons**: Borealis removed (shipped only in 5.18). Folder lines (ending in "/") in `obsolete-files.txt`, limited to Discovery's places. `icons::fix_missing` (run by `discovery notify`), `icons::icon_downloads`, `icons::FIND_MORE_URL`; Personalization gains Find more icon sets and one-click Add for recent downloads.

## Added in build 5.18

- **Icon sets**: `icons::SETS` holds the display names (Starlight = `Discovery`, Nebula = `Discovery-Nebula`, Borealis = `Discovery-Borealis` (5.18 only), COSMIC). `make-icon-theme.py` also builds Nebula from `tools/icon-extras/nebula/` (inherits Discovery). Borealis is Noctilucent Glass 6.1 shipped as is. apply-defaults lets all three through.

## Added in build 5.17

- **Icon sets of your own**: `icons::add_from` (archive or folder into `~/.local/share/icons`, staged then moved, reserved names refused), `icons::added`, `icons::remove`, `icons::preview_icon`; Personalization cards plus Add/Remove; `discovery icons add FILE | remove NAME | NAME`. iced gains the `svg` feature for previews.

## Added in build 5.16

- **Ground Control**: Personalization previews the same four apps (`SAME_APPS` in welcome.rs) for both icon sets.

## Added in build 5.15

Fixes from three outside audits of 5.13 (verdicts in the project's `Build/Audit-5.13-Review.md`).
- **Core**: `util::write_atomic` works on the FAT startup partition; `readonly::relock_after_pacman` for the pacman hook; `deploy::finalize` survives a stale staged marker; person-set `/etc/discovery` switches pass the /etc merge (`etcmerge::PERSON_SET`).
- **Upgrades**: `upgrade.sh` exits 10 on "n" (download kept); checksum checked without a shell; `discovery-auto-update.service` retries after 3 hours.
- **Installer and repair**: drive size check before erase, shared-ESP `loader.conf` kept, required units verified, `Msg::Rescan`; repair reads flat lsblk output and signs loaders.
- **Ground Control**: folds for older versions and AI helpers, COSMIC icon previews (`usr/share/discovery/icon-previews/cosmic`), file choosers via `rfd` (desktop portal).
- **Zen**: `discovery zen-menu short|full` (`discovery_core::zen`, `usr/share/discovery/zen/menu.css`).
- **Other**: `discovery-installer --keyboard-labels ROOT` after each upgrade overlay, `/etc/discovery/apparmor-enforce`, Pisces wallpaper retired (obsolete-files), `input-remapper` out of the catalog.

## Added in build 5.13

- **Icons**: the 11 brand app icons join `tools/icon-extras/coded/` (fitted by `coded/svg/brand.py` from ChatGPT's drawings), so every app picture is a coded-language picture.

## Added in build 5.12

- **Icons**: `tools/icon-extras/coded/` holds the "Calculator language" app icons drawn as code (82 PNGs named by icon-map picture; sources, `draw.py` and `render.sh` in `coded/svg/`). `make-icon-theme.py` uses them ungraded and unscaled, adding only the shared shadow. Other app pictures: `tools/icon-extras/even.py` runs after the grade (same coverage, saturation cap, shared shadow at 48 px and up). `tools/icon-extras/redrawn/` (graded redraws) is empty for now. Handy's entry uses `org.discoveryos.Handy`. `icons::current` reads COSMIC's theme setting for the current mode; `icons::set` writes v1 and v2.
- `apply-defaults` hides Manage Printing and Gscriptor by `Name=`, and points Handy's entry at its icon.
- Ground Control's update run is logged to `~/.local/state/discovery/ground-control-update.log`.
- **Battery**: `usr/lib/discovery/bin/power-auto` (udev rule `90-discovery-power.rules`, `discovery-power.service`, system-sleep hook) switches to Power Saver on battery and back on mains; `discovery power-saver on|off` (`policy::set_power_saver_auto`), `discovery power` report. `memory-tune` + `60-discovery-power.conf` tune zram and the watchdog. Zen prefs master is `usr/share/discovery/zen/discovery.js`, copied by `discovery-zen-defaults.service`. Checked by `tests/power.sh`.

## Added in build 5.11

- **Icons**: `tools/make-icon-theme.py` grades mostly-blue app pictures with `drift()` (OKLab: strong chroma eased, hue drifting diagonally mint to lavender/rose, slight lift; `KEEP` = the owner's favourites, `LIFT` = app drawer brightened, `DRIFT_SETTINGS` per picture) and takes pictures from `tools/icon-extras/pictures` over the set's: closed folders (`places`) and about 20 file types, drawn as SVG by `tools/icon-extras/draw.js` (`node tools/icon-extras/draw.js a|b`, a = one colour, b = colour per folder; needs Playwright's Chromium). `tools/icon-map.txt` gains the common MIME names (so COSMIC's and Pop's specific icons don't win), `user-desktop`, `folder-templates`, `folder`, `com.system76.CosmicMonitor`, `preferences-system-network` and `cups`. The icon switch (`discovery_core::icons::set`) also writes `icon_theme` in `com.system76.CosmicTheme.{Dark,Light}[.Builder]/v*/` (newer COSMIC reads it there; skel has them) and restarts the panel, app library and launcher (`refresh_desktop`).
- **Background setup**: Ground Control reads the setup queue (`read_jobs`) every 3 s while something is waiting: progress on Home, Local AI's state and the assistants' **Open** buttons on AI helpers (`cosmic-term -e bash -lc 'claude; exec bash'`). The app picker counts queued, not yet failed parts and apps as added.
- **Wallpapers**: `aurora-lights`, `deep-field`, `ground-station`, `night-ocean` removed (obsolete-files); skel and COSMIC's default point at `aurora.jpg`, and `apply-defaults` rewrites any `CosmicBackground` config (system or `/home/*`) that named a retired one.
- **Glass** unlock theme removed (obsolete-files); `apply-defaults` moves `Theme=discovery-glass` to Orbit.
- `gscriptor.desktop` override with `Hidden=true` in `/usr/local/share/applications`. The guide page's style paints `html` dark (pandoc's template painted it light, giving white bars).

## Added in build 5.10

- **Dart cursors** in the Discovery theme (`usr/share/icons/Discovery/cursors`, 16 Xcursor files at 24/32/48/64 px). Sources, `gen-svg.js` and `build-cursors.py` are in `data/cursors/discovery-src/`; `tools/add-cursors.py PREBUILT.tar.gz` copies the built files in and writes their 87 alias links into `iso/links.txt`. Default for everyone: `apply-defaults` writes `usr/share/icons/default/index.theme` (`Inherits=Discovery`; written, not shipped, in case a package owns it), `usr/lib/environment.d/60-discovery-cursor.conf` sets `XCURSOR_THEME`/`XCURSOR_SIZE`, and `90_discovery-cursor.gschema.override` sets GTK's default (compiled by `apply-defaults` after an upgrade). `icons::cursor_first_time` points a personal `~/.icons/default` that still says Adwaita at Discovery, once. Falls back to Adwaita (`adwaita-cursors`).
- **Zen defaults for new installs**: `var/lib/flatpak/extension/app.zen_browser.zen.systemconfig/x86_64/stable/defaults/pref/discovery.js` (default prefs through Zen's systemconfig extension) and a seeded profile in `etc/skel/.var/app/app.zen_browser.zen/config/zen/` (Personal and Work spaces, welcome screen skipped). The kit and its first-install checks are in the project's `defaults/zen/`.
- **uBlock Origin in Zen** on new installs: `policies/policies.json` in the same systemconfig extension (`ExtensionSettings`, `normal_installed` from addons.mozilla.org).
- **Wallpapers**: six more added to `usr/share/backgrounds/discovery/` (`aurora-lights.jpg`, the new skel default, plus `einstein-ring`, `glacier-hollow`, `ground-station`, `midnight-pools`, `pisces`); the five generated ones stay. COSMIC's stock set is kept out: `NoExtract = usr/share/backgrounds/cosmic/*` (in `defaults/pacman.conf`, and added to an existing `pacman.conf` by `apply-defaults`), `apply-defaults` deletes any already unpacked and points COSMIC's built-in default (`usr/share/cosmic/com.system76.CosmicBackground*/v1/all`) at Aurora; the icon-themes path hook also watches those paths. The installer now runs `apply-defaults` on the new system (a fresh copy has had no package change to trigger the hooks).
- **Report a bug** (`crates/discovery-core/src/bug.rs`): `discovery bug ["sentence"] [--last] [--screenshot] [--no-ai] [--yes]`, `discovery bug list`, and a section on Ground Control's Get help page. Only offered when `claude::ai_set_up` (a Claude key, or Local AI with a model on disk); otherwise the command answers like an unknown word and help leaves it out (`HELP_BUG`). Topics are guessed from the sentence (Wi-Fi, updates, input, display, sound, Bluetooth, power, start-up, printing, AI) and pick journal units and search words; `clean()` swaps user, home, computer name, Wi-Fi connection names, DMI serials and machine-id, MAC, IPv4 and IPv6 addresses for placeholders before anything is sent. `claude::answer_with` routes like `discovery ask` (Sonnet, or Local AI). Reports: `~/.local/state/discovery/bugs/discovery-bug-NN.md`, copied to Downloads; a build's change-log line containing "bug report NN" marks it fixed.
- **Damaged Flatpak store** (5.24): `setup::flatpak_install` repairs (`flatpak repair --system` + update) and retries once when `flatpak_store_damaged` matches; the health check offers `discovery fix app-store`, also in Fix a problem › More fixes; Ground Control shows `setup::plain_error`.
- **Dictation extra** (`ai/dictation` in `data/catalog.json`, run step `handy` in `setup.rs`): downloads Handy's newest AppImage from GitHub releases, unpacks it into `/var/lib/discovery-handy/app` (no FUSE), `/usr/local/bin/handy`, an app entry, autostart (`--start-hidden`) and Super + H in the person's COSMIC custom shortcuts (`setup::dictation_shortcut`, merged, once). `discovery dictate` toggles it (`handy --toggle-transcription`), the action the mouse buttons page will bind. Pastes with `ydotool` (5.23; wtype can't press keys on COSMIC): `allow_uinput` gives the person at the computer `/dev/uinput`, `discovery-ydotoold.service` (user unit, enabled globally; apply-defaults links it on upgraded systems that have Handy) runs the helper, and an old `wtype` is removed because Handy tries it first. Handy's own Ctrl + Alt + Space can't work on Wayland; Super + H is the shortcut.
- **Ground Control icon**: hicolor's `org.discoveryos.Welcome` now uses the Discovery set's drawing (the old Dish SVG and 32 px PNG are in `obsolete-files.txt`), so COSMIC's icon theme shows the same icon.

## Added in build 5.9

- **Discovery icon theme** (`usr/share/icons/Discovery`, built by `tools/make-icon-theme.py` from the final icon set using `tools/icon-map.txt`). Fixed sizes 16, 32, 48, 64, 128 and 256 (48 to 128 downscaled from 256); `Inherits=Cosmic,Pop,hicolor`. One real file per picture, named by its first icon name; other names are links listed in `iso/links.txt` (made by `build.sh` and `make-upgrade.sh`). Status icons are left out because the panel uses COSMIC's symbolic ones. Discovery's own app icons are also in hicolor, so they look right with COSMIC's icons.
- **Default**: `etc/skel/.config/cosmic/com.system76.CosmicTk/v1/icon_theme` is `"Discovery"`. On upgraded computers `discovery notify` (a user timer) switches each account once (`icons::first_time_default`, marker `~/.local/state/discovery/icons-default`) if it has no icon setting yet.
- **Only two themes offered**: `apply-defaults` adds `Hidden=true` to every other theme's `index.theme` (COSMIC Settings skips hidden themes); the `95-discovery-icon-themes.hook` path hook re-applies it when packages replace those files, and `deploy` now runs `apply-defaults` in the new version after unpacking an upgrade.
- **Switch**: Ground Control › Settings › Icons, or `discovery icons discovery|cosmic`.

## Added in build 5.8

- **Claude helpers** (`crates/discovery-core/src/claude.rs`). The person's own key in `~/.config/discovery/claude.key` (0600); never in the ISO, the source or an upgrade, and never on a command line: requests go through `curl --config -`, so the key arrives on curl's stdin, and the body is a 0600 file in `$XDG_RUNTIME_DIR`. Without a key the helpers stay hidden. Model names, effort and prices are in `usr/share/discovery/claude.json`, overridden key by key by `~/.config/discovery/claude.json` (Haiku 5.5 for Explain this, Sonnet 5.5 for questions, Opus 5.5 for `--think`). Spending is counted per month in `~/.local/state/discovery/claude-usage.json`; at the limit, Local AI answers if it is there. `who` is `claude`, `local` or `battery` (Local AI on mains power).
- **`discovery ask`**: question, piped text, `--last` (the bashrc's `discovery` function passes the previous command and its exit status), `--think`, `--local`, `more` (follow-up from `ask-last.json`), `setup` (`--key` reads stdin, `--remove`, `--limit N`, `--who`), `status`. The system prompt includes `discovery_core::HELP`, so answers use real commands. Debug builds can point at a stand-in server with `DISCOVERY_TEST_CLAUDE_API`.
- **Ground Control**: the AI helpers page (`Page::Ai`), Explain this on health checks that are not fine and on a failed update. `discovery-installer --welcome --page ai` opens that page.
- **Launcher**: a pop-launcher plugin in `usr/lib/pop-launcher/plugins/discovery-ask/` runs `discovery launcher-ask`; it asks on Activate (Enter) only, shows up to four lines, copies a line with `wl-copy`, and "Open full answer" opens Ground Control.
- **Plain app names in updates**: `app_update_words` turns `flatpak remote-ls --updates` into "Zen, Firefox and app support files"; flatpak runs with `XDG_DATA_DIRS` set, so its search-path note is gone.

## Added in build 5.7

- **Ground Control redesign** (`crates/discovery-installer/src/welcome.rs`): pages in a side bar (`Page`, `NAV`) instead of stacked cards, a Home page with the health ring and tiles, and a row of pill buttons under 760 px. Drawings are canvas code in `gc_art.rs` following `mockups/ground-control/ground-control-demo.html` (800 x 360 stage, SVG path data read by `svgpath.rs`); screen 1 is four stacked canvases because a canvas puts images above its lines. A std thread ticks them only while visible (33 ms in the tour, 50 ms on Home, nothing when the window is in the background).
- **Updates in Ground Control.** `discovery update --progress-lines` prints `@step`, `@progress PCT<TAB>DETAIL` and `@done` lines (`progress::start_lines`); Ground Control runs it with pkexec in a subscription and shows the steps. Closing while it runs waits for it to finish. `org.discoveryos.Update.desktop` is removed; upgrades delete files listed in `usr/share/discovery/obsolete-files.txt` (`deploy::remove_obsolete`). `discovery weekly-updates on|off` enables or disables `discovery-auto-update.timer`.
- **Defaults for new accounts**: `etc/skel/.config/cosmic/com.system76.CosmicComp/v1/focus_follows_cursor` is `true`. The running list is `knowledge/Build/New-Install-Defaults.md` in the project.
- **Home folder tidy**: `upgrade.sh` logs to `~/.local/state/discovery/upgrade.log`, moves `~/discovery-upgrade.log`, `~/discovery-state.txt` and `~/discovery-upgrade-backup` there, and adds `paru-bin` and `Projects` to `~/.hidden` (COSMIC Files honours it).
- **App icon**: `org.discoveryos.Welcome` in hicolor (SVG and PNGs), the Dish.

## Added in build 5.6

- **Progress screen** for `discovery update` and upgrades (`crates/discovery-core/src/progress.rs`). It draws on `/dev/tty`, so it works while `upgrade.sh` logs stdout; pacman runs with stdin empty and its output is parsed (`in_stage_watched` in `deploy.rs`), downloads measured by bytes arriving in `/var/cache/pacman/pkg`. Off without a terminal (background updates, Ground Control) or with `DISCOVERY_PLAIN=1`. Typed keys are flushed at the end.
- **Quick unlock-screen switching.** The `discovery` mkinitcpio hook puts every design and `discovery-unlock-pick.service` (`usr/lib/discovery/initrd/unlock-pick`) in the startup image; `discovery unlock-screen NAME` writes `loader/credentials/discovery-unlock.cred` on the ESP, which systemd-stub passes in as `/.extra/global_credentials/`. Images without the picker (marker `/etc/discovery/unlock-designs-in-image`) still get a mkinitcpio rebuild.
- **Play it** plays `usr/share/discovery/unlock-previews/NAME.webm` (recorded by `tools/make-unlock-videos.sh`) with GStreamer, full screen on Wayland. gtk3 and the X11 Plymouth preview are gone.
- **AUR hint** in the bashrc `sudo`/`pacman` wrappers after a failed `pacman -S`.

## Added in build 5.5

- **Signing in once and Lock Screen.** greetd 0.10.3 ignores `service` under `[initial_session]`, so `policy::greeter_with_auto_sign_in` also points `[general] service` at `discovery-sign-in-once` (remembering the old value in a comment, restored when it is turned off). `discovery read-only --at-boot` moves older setups over. `discovery doctor` flags a desktop registered as a text console (`health::desktops_registered_wrong`), fixed by `discovery fix desktop-session`.
- **Koi, "Stars drift home".** Layers drawn from `tools/art/koi-unlock.html` by `tools/make-koi-art.py`, which also writes their positions into the script. The koi bloom once systemd reports `systemd-cryptsetup@…` or `sysroot.mount` as started (Plymouth's update-status), or 8 seconds after Enter with no new prompt.
- **AUR in an Arch box** (`aur`, a link to `box`): paru builds in the box with `PKGDEST` in the box's folder; a built package with driver, firmware, udev, systemd-system, modprobe or PAM files is offered for the host with `pacman -U` (undo point as usual). Boxes with apps or commands in the launcher are never tidied away.
- **Live unlock preview** (`/usr/lib/discovery/bin/unlock-preview NAME`): Plymouth's X11 renderer in `unshare -rn`, theme chosen with `plymouth.splash=`. GTK 3 is fetched on first use (`discovery unlock-screen --preview-setup`).
- **Install DiscoveryOS** stays on installed systems (a demo outside the USB session); `deploy::LIVE_ONLY` is gone. Upgrades keep each theme's `keyboard.png`.

## Added in build 5.4

- **Change apps and use cases** (`discovery-installer --apps`, opened from Ground Control) has Apps and Use cases tabs. Parts already set up are found from the first-start list and from installed packages, and new picks go to `discovery apps --add`.
- **Unlock screen pictures** in `/usr/share/discovery/unlock-previews/`, drawn by `tools/make-unlock-previews.py` from each theme's own pictures; Ground Control shows them.
- **Live-USB-only files** (`deploy::LIVE_ONLY`, the installer's launcher) were left out of upgrade files (undone in 5.5).

## Added in build 5.3

- **Koi unlock screen** (`discovery-koi` Plymouth theme, art source in `tools/art/`). Orbit stays the default.
- **Use cases** (the installer's old Extras step, now before Apps). `data/catalog.json` extras may have `groups` (`kind` "one" or "multi") with parts naming their `group`, and a `note`. New set-up steps in `setup.rs`: `kiwix-folder`, `zim:DIR/PREFIX` (newest Kiwix copy, found at download time), `claude-code` (Anthropic's installer, run as the person), `firewall:SERVICE` or `firewall:PORT/tcp`.
- **Drive step** names the system it would remove or keep: Windows 10 or 11 from the `CurrentBuildNumber` in its SOFTWARE registry file (read with `ntfscat`), Linux from `os-release` on a read-only mount. Unused space and Replace one part moved under More options.
- **Ground Control's Local AI card** sets the folders, read or edit, and where models are kept (`~/.config/discovery/ai.json`, `discovery ai models`). The installer sets no folders.

## Added in build 5.2

- **Signing in once** goes through `/etc/pam.d/discovery-sign-in-once` (greetd's rules plus `XDG_SESSION_TYPE=wayland`), so logind registers a Wayland session and the panel's lock button works. Older setups are moved over at startup.
- **Steam Controller (2026):** `hidapi` and `61-discovery-steam-controller.rules` in the base system.
- **Leaner:** no `cups-pdf`; Document Scanner is an app pick; CJK fonts only for zh/ja/ko installs; `discovery-flathub` runs once per startup until Flathub is ready.

## Added in build 5.1

| Command | What it does |
| --- | --- |
| `discovery apparmor` | AppArmor (`crates/discovery-core/src/apparmor.rs`). Enforces only avahi-daemon and dnsmasq; `discovery-apparmor.service` puts every other profile in complain mode (the compiled complain-mode copies are kept in `/var/cache/discovery/apparmor-watch` and only loaded at later starts; they are made again when the kernel, the parser or anything under `/etc/apparmor.d` changes), and AppArmor 4's allow-only (unconfined) profiles stay as shipped. `lsm=` is added in the next version's command line only (`bootcfg::write_identity`), so the automatic fallback covers it. `on`, `off` (`/etc/discovery/apparmor-off`). |

## Added in build 5

| Command | What it does |
| --- | --- |
| **Ground Control** | The Welcome app's new name (`ground-control`, or `discovery-installer --welcome`). Shows a banner after a failed update, a Dev boxes card, and a "Protect system files" switch. |
| `discovery failed-update` | After an update did not start: shows what happened. `--ok` keeps this version (the failed update is not tried again by itself); `--report` saves a startup report to your home folder. |
| `discovery read-only` | System files are read-only while you work (`discovery-readonly.service`); pacman unlocks them through two hooks, and Discovery commands that run as administrator do too. `on`, `off`, `unlock` (until the next restart). |
| `ubuntu`, `debian`, `fedora` | Dev boxes (Distrobox on Podman, set up the first time): a terminal in that Linux, or `ubuntu CMD` to run one command. Pasting an apt or dnf line offers to run it in a box. Updated weekly, removed after 60 days unused (`box --list`, `box --remove NAME`). |

## Added in build 4.2

| Command | What it does |
| --- | --- |
| `discovery recovery` | The recovery menu. "DiscoveryOS: Recovery" in the startup menu opens it before the desktop (`discovery-recovery-check.service` reads systemd-boot's `LoaderEntrySelected`); `--restart` restarts into it once. |
| `discovery fix drive-names` | Gives an existing install the new drive names ("DiscoveryOS", "DiscoveryOS (locked)"); `--undo` puts the old ones back. |
| `discovery flathub` | Run once per startup by `discovery-flathub.timer` (every 30 minutes while offline): enables or adds Flathub for the COSMIC Store when it's missing. |
| `discovery stage-packages PKG…` | Used by upgrade files: installs `usr/share/discovery/upgrade-packages.txt` into the prepared version. |

## Added in build 4

| Command | What it does |
| --- | --- |
| **Ground Control** (app; "Welcome to DiscoveryOS" before build 5) | Look after the computer without a terminal: tour, health check with Fix buttons, update status, settings switches, the guide offline, and a change log of every build. |
| `discovery about --all` | What changed in every build. `discovery about` gives the full build number (3.1, 3.2, 4). |
| `discovery upgrade [FILE]` | Bring in a new build as a new system version: since 5.37 the newest signed release from GitHub, otherwise the newest `discovery-upgrade-build*.tar.gz` in Downloads (deleted afterwards). `--check` only looks, `--online` / `--offline` pick one source. |
| `discovery fix` | List fixes for known problems; `discovery fix usb-wait` and `discovery fix boot-entry` apply them (`--undo` where it applies). |
| `discovery doctor --save` | Run by `discovery-doctor.timer` after startup and every 4 hours; Ground Control reads `/var/lib/discovery/health.json`. |

Making a build's upgrade file: `cargo build --release && bash tools/make-upgrade.sh`
(only `/etc` files listed in `tools/upgrade-etc.txt` go in). The offline guide
is `data/guide.html`, made with `bash tools/make-guide-html.sh GUIDE.md`.

## Added in the second build

| Command | What it does |
| --- | --- |
| `discovery undo` | Return to how the system was before the last `pacman -S` or `-R`. A copy is taken before every such change (`discovery undo --list`). |
| `discovery back 2` | Go back two versions. Up to five versions are kept. |
| `discovery pin` / `discovery unpin` | Keep a version for good. The system as installed (Original) and a monthly Checkpoint are kept automatically. |
| `discovery added` / `discovery reset` | List what was added with pacman since installing, or prepare a system without it. `--export` and `--use` carry the list to another computer. |
| `discovery hotspot-updates on\|off` | Let the weekly background update use a phone hotspot. Off at first; `update` by hand works on any connection. |
| `discovery weekly-updates on\|off` | Prepare an update by itself each week (on at first). Ground Control's Updates page has the same switch. |
| `discovery ask "QUESTION"` | Ask Claude (or Local AI) about the laptop; `COMMAND \| discovery ask`, `--last`, `--think`, `--local`, `more`. Never runs anything. |
| `discovery ask setup` | Add or remove the Claude key, set the monthly limit and who answers. |
| `discovery icons discovery\|cosmic` | Use Discovery's own icons or COSMIC's (also in Ground Control › Settings › Icons). |
| `discovery secureboot` | Secure Boot with this computer's own keys (also a switch in the installer). Every later update signs its startup image. |
| `discovery pin-unlock on\|off` | Unlock the drive with a short PIN held by the security chip. Needs Secure Boot; the password keeps working. |
| `discovery fingerprint on\|off` | Accept a fingerprint at sign-in and administrator prompts. |
| `discovery scheduler on\|off` | The LAVD scheduler (on by default). |

Also new: updates prepare themselves weekly in the background (on mains
power and off metered connections) and never restart the computer; the Zen
browser is on the ISO itself (Firefox instead if Flathub cannot be reached
while building); five wallpapers with Aurora as the default; the ISO is
signed with a key kept in `~/.config/discovery-os`; LACT and Input Remapper
in the Games extra; a few more kernel hardening settings.

None of the Secure Boot, PIN, fingerprint or scheduler parts could be run
in the development sandbox. Their decision logic is covered by the tests;
the first real use is the test.

## Added in the third build

The owner's guide (`data/guide.html`, also in Ground Control) explains each of these.

- **Drive choices:** erase, next to Windows, unused space, replace one partition, or by hand. A before-and-after picture on the last step.
- **Repair mode** on the USB stick: start an earlier build, fix the startup menu, rescue files.
- **Internet panel**, automatic time zone, pre-checks, larger text.
- **Found in this computer:** NVIDIA's driver and firmware updates at first start.
- **Local AI** extra: Ollama, Open WebUI, voice, and a guarded file service (`crates/discovery-core/src/ai.rs`).
- **Welcome window** (Ground Control since build 5) and a standalone app picker (`discovery-installer --welcome`, `--apps`).
- `discovery ai`, `discovery windows`, `discovery about`.

Left out on purpose:

- **Other filesystems (ext4, XFS).** Versions, going back and file history are built on Btrfs subvolumes; without them the system could not update at all.
- **Sharing Windows's startup partition.** It is 100 MB and a single startup image does not fit. DiscoveryOS makes its own.
- **A screen reader inside the installer.** The toolkit it is drawn with exposes nothing for one to read. The live desktop's own screen reader (Super+Alt+S) works everywhere else.
- **A signed package repository.** There are no Discovery packages to serve yet, and nowhere chosen to host them.
- **Proton Drive and USB backup switches** in the welcome window. File history is shown; the rest is in the guide.
- **A separate /home partition** in the by-hand screen.

## How it works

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

## What is in here

    build.sh        one command to build the ISO
    crates/
      discovery-core/       versions, updates, settings carry-over, keyboards, catalog
      discovery/            the `discovery` command
      discovery-installer/  the installer window and its disk helper
    data/catalog.json       apps and extras offered by the installer
    iso/                    archiso profile: packages, units, defaults, unlock screen
    assets/fonts/           Space Grotesk and Inter (SIL Open Font License)
    tools/make-art.py       draws the wallpaper and unlock-screen pictures
    vendor/iced_graphics/   iced 0.13 with one crash fix from 0.14
    tests/                  see below

To see the installer without building an ISO (needs Rust):

    cargo run -p discovery-installer

Outside a DiscoveryOS USB session it runs as a demonstration and never
touches a drive.

## Tests

`tests/disk.sh` divides up drive images the way the installer does on a real drive, including shrinking a real NTFS filesystem (needs `sfdisk`, `sgdisk` and `ntfs-3g`; skipped without them).

    sudo tests/run-all.sh

| Test | What it exercises |
| --- | --- |
| `cargo test` | Settings carry-over, version names, boot entries, dates, keyboards, catalog, drive list |
| `tests/versions.sh` | Updates, failed updates, going back, clean-up and file history on a real scratch Btrfs filesystem (the package manager is a stand-in) |
| `tests/install.sh` | The installer's disk work on scratch devices (pacman, mkinitcpio and bootctl are stand-ins) |
| `tests/defaults.sh` | The script that re-applies defaults after package changes |

## Not yet verified on real hardware

These parts could not be run where this was written, because that needs a
booting Arch system:

- the ISO build itself and the package list
- the USB session starting COSMIC and the installer
- partitioning a real drive, and unlocking it at startup
- the real startup image and boot loader
- a real pacman update inside a new version
- every extra (Steam, Android, developer tools, smart cards)

The first build and first virtual-machine install are the test of those.

## Not included yet

- Local AI and the Windows virtual machine extras
- COSMIC built from its development branch
- Automatic set-up of the Noctilucent COSMIC theme (the wallpaper is included)
- Fingerprint sign-in (the software is installed, not switched on)
- NVIDIA's own driver (the open driver is used)
- Secure Boot signing
- Phone-only (ARM) Android apps and the F-Droid store inside Android
- A window for updates and for adding apps later (both work from the terminal)
