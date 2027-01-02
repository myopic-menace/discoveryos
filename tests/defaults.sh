#!/usr/bin/env bash
# Checks the script that re-applies DiscoveryOS defaults after package changes.
# shellcheck disable=SC2016
set -euo pipefail
# shellcheck source=tests/whole-grep.sh
. "$(dirname "$0")/whole-grep.sh"
cd "$(dirname "$0")/.."
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
pass=0
check() { if eval "$2"; then pass=$((pass + 1)); printf '  ok   %s\n' "$1"; else printf '  FAIL %s\n' "$1"; exit 1; fi; }
mkdir -p "$T"/{etc/pacman.d,etc/discovery,usr/lib,usr/share/discovery}
cp -R iso/airootfs/usr/share/discovery/defaults "$T/usr/share/discovery/"
# What Arch's own packages put there.
printf 'NAME="Arch Linux"\nID=arch\n' > "$T/usr/lib/os-release"
printf '[options]\nHoldPkg = pacman glibc\n[core]\nInclude = /etc/pacman.d/mirrorlist\n' > "$T/etc/pacman.conf"
printf '#Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n' > "$T/etc/pacman.d/mirrorlist"
printf 'passwd: files systemd\nhosts: mymachines resolve [!UNAVAIL=return] files myhostname dns\nnetworks: files\n' > "$T/etc/nsswitch.conf"
touch "$T/usr/lib/libnss_mdns_minimal.so.2"
echo "2026/11/30" > "$T/etc/discovery/pin"
printf '# /etc/bash.bashrc\nPS1="[\\u@\\h \\W]\\$ "\n' > "$T/etc/bash.bashrc"
run() { DISCOVERY_ROOT="$T" bash iso/airootfs/usr/lib/discovery/bin/apply-defaults; }
run
# A later migration must not overwrite the only copy of an earlier custom
# configuration. Rehearse independently of the rest of these defaults.
P="$T/pacman-preserve"; mkdir -p "$P/etc/pacman.d" "$P/usr/share/discovery" "$P/usr/lib"
cp -R iso/airootfs/usr/share/discovery/defaults "$P/usr/share/discovery/"
touch "$P/usr/lib/os-release"
printf '[options]\n# first custom file\n' > "$P/etc/pacman.conf"
DISCOVERY_ROOT="$P" bash iso/airootfs/usr/lib/discovery/bin/apply-defaults
printf '[options]\n# second custom file\n' > "$P/etc/pacman.conf"
DISCOVERY_ROOT="$P" bash iso/airootfs/usr/lib/discovery/bin/apply-defaults
check "repeated migration preserves both previous package settings" 'grep -qx "# first custom file" "$P/etc/pacman.conf.before-discovery.~1~" && grep -qx "# second custom file" "$P/etc/pacman.conf.before-discovery" && grep -q discovery-options.conf "$P/etc/pacman.conf"'
rm "$P/etc/pacman.conf.before-discovery"
mkdir "$P/etc/pacman.conf.before-discovery"
printf '[options]\n# keep live file\n' > "$P/etc/pacman.conf"
check "when saving previous package settings fails, the person's own stay" '! DISCOVERY_ROOT="$P" bash iso/airootfs/usr/lib/discovery/bin/apply-defaults 2>/dev/null && grep -qx "# keep live file" "$P/etc/pacman.conf" && ! grep -q discovery-options.conf "$P/etc/pacman.conf"'
check "and the other settings are put in all the same" 'grep -q "^NAME=\"DiscoveryOS\"" "$P/usr/lib/os-release" && [ -e "$P/etc/pacman.d/discovery-options.conf" ]'
rmdir "$P/etc/pacman.conf.before-discovery"
mkdir "$P/bin"
real_install="$(command -v install)"
printf '#!/bin/bash\ncase "${@: -1}" in */pacman.conf|*.discovery-new.*) printf partial > "${@: -1}"; exit 1 ;; esac\nexec "%s" "$@"\n' "$real_install" > "$P/bin/install"
chmod +x "$P/bin/install"
check "an interrupted replacement preserves the live package settings" '! PATH="$P/bin:$PATH" DISCOVERY_ROOT="$P" bash iso/airootfs/usr/lib/discovery/bin/apply-defaults 2>/dev/null && grep -qx "# keep live file" "$P/etc/pacman.conf" && ! grep -q "partial" "$P/etc/pacman.conf" && grep -qx "# keep live file" "$P/etc/pacman.conf.before-discovery" && [ -z "$(ls "$P"/etc/*.discovery-new* 2>/dev/null)" ]'
check "the terminal colours are switched on for every shell, once" 'run; [ "$(grep -c /usr/share/discovery/bashrc "$T/etc/bash.bashrc")" = 1 ]'
check "system is named DiscoveryOS, still marked Arch-like" 'grep -q "^NAME=\"DiscoveryOS\"" "$T/usr/lib/os-release" && grep -q "^ID_LIKE=arch" "$T/usr/lib/os-release"'
check "package settings include the 32-bit repository and the options file" 'grep -q "^\[multilib\]" "$T/etc/pacman.conf" && grep -q "^Include = /etc/pacman.d/discovery-options.conf" "$T/etc/pacman.conf" && [ -f "$T/etc/pacman.d/discovery-options.conf" ]'
check "package source is the dated archive" 'grep -qx "Server = https://archive.archlinux.org/repos/2026/11/30/\$repo/os/\$arch" "$T/etc/pacman.d/mirrorlist"'
check "local device names are looked up" 'grep -qx "hosts: mymachines mdns_minimal \[NOTFOUND=return\] resolve \[!UNAVAIL=return\] files myhostname dns" "$T/etc/nsswitch.conf"'
check "pacman asks before removing the kernel, systemd or the sign-in screen (once, after the first HoldPkg line)" '[ "$(grep -c "^HoldPkg" "$T/etc/pacman.conf")" = 2 ] && grep -q "^HoldPkg .*linux .*systemd .*cosmic-greeter" "$T/etc/pacman.conf" && grep -q "^HoldPkg .*linux .*systemd" iso/airootfs/usr/share/discovery/defaults/pacman.conf'
echo "# my own change" >> "$T/etc/pacman.conf"; run
check "running again changes nothing and keeps personal edits" 'grep -q "my own change" "$T/etc/pacman.conf" && [ "$(grep -c mdns_minimal "$T/etc/nsswitch.conf")" = 1 ]'
echo "2026/12/05" > "$T/etc/discovery/pin"; run
check "a new package date replaces the old source line" 'grep -q "repos/2026/12/05/" "$T/etc/pacman.d/mirrorlist" && ! grep -q "2026/11/30" "$T/etc/pacman.d/mirrorlist"'
printf 'NAME="Arch Linux"\n' > "$T/usr/lib/os-release"; run
check "the name is restored after the Arch package overwrites it" 'grep -q "DiscoveryOS" "$T/usr/lib/os-release"'
echo "garbage" > "$T/etc/discovery/pin"; cp "$T/etc/pacman.d/mirrorlist" "$T/m"; run
check "a damaged date file is ignored" 'cmp -s "$T/m" "$T/etc/pacman.d/mirrorlist"'
# A nearby mirror is asked first for package files (5.46).
echo "2026/12/05" > "$T/etc/discovery/pin"
check "a nearby mirror is asked first, once, before the dated archive" '[ "$(grep -c "^CacheServer = " "$T/etc/pacman.d/mirrorlist")" = 1 ] && [ "$(grep -v "^#" "$T/etc/pacman.d/mirrorlist" | head -n1)" = "CacheServer = https://geo.mirror.pkgbuild.com/\$repo/os/\$arch" ] && [ "$(grep -v "^#" "$T/etc/pacman.d/mirrorlist" | tail -n1)" = "Server = https://archive.archlinux.org/repos/2026/12/05/\$repo/os/\$arch" ]'
echo "2026/12/08" > "$T/etc/discovery/pin"; run
check "a new package date keeps the nearby mirror" 'grep -q "repos/2026/12/08/" "$T/etc/pacman.d/mirrorlist" && [ "$(grep -c "^CacheServer = https://geo.mirror.pkgbuild.com/" "$T/etc/pacman.d/mirrorlist")" = 1 ] && [ "$(grep -vc "^#" "$T/etc/pacman.d/mirrorlist")" = 2 ]'
printf '# closer to home\nhttps://mirror.example.org/archlinux/\n' > "$T/etc/discovery/fast-mirror"; run
check "another mirror can be named" '[ "$(grep "^CacheServer" "$T/etc/pacman.d/mirrorlist")" = "CacheServer = https://mirror.example.org/archlinux/\$repo/os/\$arch" ]'
printf 'https://x.example.org/a\nServer = https://evil.example.org\n' > "$T/etc/discovery/fast-mirror"; printf 'http://plain.example.org\n' > "$T/etc/discovery/fast-mirror"; run
check "an address that is not plain https is not used" '[ "$(grep "^CacheServer" "$T/etc/pacman.d/mirrorlist")" = "CacheServer = https://geo.mirror.pkgbuild.com/\$repo/os/\$arch" ] && ! grep -q plain "$T/etc/pacman.d/mirrorlist"'
echo off > "$T/etc/discovery/fast-mirror"; run
check "the word off takes the nearby mirror out and leaves the archive" '! grep -q "^CacheServer" "$T/etc/pacman.d/mirrorlist" && grep -q "^Server = https://archive.archlinux.org/repos/2026/12/08/" "$T/etc/pacman.d/mirrorlist"'
rm "$T/etc/discovery/fast-mirror"; run
check "without the file the nearby mirror is back" '[ "$(grep -c "^CacheServer = https://geo.mirror.pkgbuild.com/" "$T/etc/pacman.d/mirrorlist")" = 1 ]'
cp "$T/etc/pacman.d/mirrorlist" "$T/m"; cp "$T/etc/discovery/pin" "$T/pin"; rm "$T/etc/discovery/pin"
printf 'Server = https://mirror.example.org/$repo/os/$arch\n' > "$T/etc/pacman.d/mirrorlist"; run
check "a mirror list that is not the dated archive is left alone" '[ "$(cat "$T/etc/pacman.d/mirrorlist")" = "Server = https://mirror.example.org/\$repo/os/\$arch" ]'
cp "$T/m" "$T/etc/pacman.d/mirrorlist"; cp "$T/pin" "$T/etc/discovery/pin"
for t in Discovery Discovery-Nebula Cosmic Pop Adwaita hicolor; do mkdir -p "$T/usr/share/icons/$t"; printf '[Icon Theme]\nName=%s\nInherits=hicolor\n' "$t" > "$T/usr/share/icons/$t/index.theme"; done
mkdir -p "$T/usr/local/share/applications"; printf '[Desktop Entry]\nName=Local AI\nExec=xdg-open http://localhost:8080\nIcon=applications-science\n' > "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop"
run; run
check "only Discovery's two sets and COSMIC's icons are offered; others are hidden once, not removed" 'for t in Discovery Discovery-Nebula Cosmic; do ! grep -q Hidden=true "$T/usr/share/icons/$t/index.theme" || exit 1; done && for t in Pop Adwaita hicolor; do [ "$(grep -c "^Hidden=true" "$T/usr/share/icons/$t/index.theme")" = 1 ] && sed -n 2p "$T/usr/share/icons/$t/index.theme" | grep -qx "Hidden=true" || exit 1; done'
mkdir -p "$T/etc/xdg/autostart" "$T/usr/local/share/applications"
printf '[Desktop Entry]\nName=Handy (dictation)\nExec=handy --start-hidden\n' > "$T/etc/xdg/autostart/org.discoveryos.Handy.desktop"
printf '[Desktop Entry]\nName=Handy\nExec=handy\nIcon=x\n' > "$T/usr/local/share/applications/org.discoveryos.Handy.desktop"
run; run
check "Handy runs unseen: no tray icon, and it starts hidden at sign-in (once)" 'grep -qx "Exec=handy --start-hidden --no-tray" "$T/etc/xdg/autostart/org.discoveryos.Handy.desktop" && grep -qx "Exec=handy --no-tray" "$T/usr/local/share/applications/org.discoveryos.Handy.desktop"'
check "Local AI's app entry gets its Discovery icon" 'grep -qx "Icon=org.discoveryos.LocalAI" "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop"'
check "Local AI's app entry opens the new chat app, once" 'grep -qx "Exec=local-ai %F" "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop" && [ "$(grep -c StartupWMClass "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop")" = 1 ]'
check "Local AI is offered in Open with, once, with the same kinds of file as a new install" '[ "$(grep -c "^MimeType=" "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop")" = 1 ] && grep -qF "$(sed -n "s/^MimeType=//p" "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop")" crates/discovery-core/src/setup.rs'
check "and never opens them by default: each kind names another app first" 'for m in $(sed -n "s/^MimeType=//p" "$T/usr/local/share/applications/org.discoveryos.LocalAI.desktop" | tr ";" " "); do grep -q "^$m=[a-z].*;$" iso/airootfs/usr/local/share/applications/mimeapps.list || exit 1; done && ! grep -q LocalAI iso/airootfs/usr/local/share/applications/mimeapps.list'
check "every Discovery app entry has an icon in the theme and in hicolor" 'for f in iso/airootfs/usr/share/applications/org.discoveryos.*.desktop; do i=$(sed -n "s/^Icon=//p" "$f"); [ -e "iso/airootfs/usr/share/icons/Discovery/48x48/apps/$i.png" ] || grep -q "Discovery/48x48/apps/$i.png ->" iso/links.txt || exit 1; ls iso/airootfs/usr/share/icons/hicolor/*/apps/"$i".* >/dev/null 2>&1 || exit 1; done'
check "every app the installer can set up has a Discovery icon in Starlight and Nebula" "python3 tests/app-icons.py"
check "the icon themes list only folders that exist" 'for t in Discovery Discovery-Nebula; do for d in $(sed -n "s/^Directories=//p" iso/airootfs/usr/share/icons/$t/index.theme | tr , " "); do [ -d "iso/airootfs/usr/share/icons/$t/$d" ] || exit 1; done; done'
mkdir -p "$T/usr/share/icons/Discovery/cursors" "$T/usr/share/icons/default"; touch "$T/usr/share/icons/Discovery/cursors/default"
printf '[Icon Theme]\nInherits=Adwaita\n' > "$T/usr/share/icons/default/index.theme"; run; run
check "the Dart cursors are everyone's default cursor, and default is never hidden" 'grep -qx "Inherits=Discovery" "$T/usr/share/icons/default/index.theme" && ! grep -q Hidden "$T/usr/share/icons/default/index.theme"'
check "the cursor theme has its pointer and the links it needs" '[ -f iso/airootfs/usr/share/icons/Discovery/cursors/default ] && grep -q "Discovery/cursors/left_ptr -> default" iso/links.txt && for l in $(grep "Discovery/cursors/" iso/links.txt | sed "s/.* -> //" | sort -u); do [ -f "iso/airootfs/usr/share/icons/Discovery/cursors/$l" ] || exit 1; done'
check "GTK and Flatpak apps get the Dart cursor by default" 'grep -qx "cursor-theme='"'"'Discovery'"'"'" iso/airootfs/usr/share/glib-2.0/schemas/90_discovery-cursor.gschema.override && grep -qx XCURSOR_THEME=Discovery iso/airootfs/usr/lib/environment.d/60-discovery-cursor.conf'
mkdir -p "$T/usr/share/backgrounds/cosmic" "$T/usr/share/backgrounds/discovery" "$T/usr/share/cosmic/com.system76.CosmicBackground/v1"
touch "$T/usr/share/backgrounds/cosmic/orion_nebula.jpg" "$T/usr/share/backgrounds/discovery/aurora.jpg"
mkdir -p "$T/home/al/.config/cosmic/com.system76.CosmicBackground/v1"
printf '(\n    output: "eDP-1",\n    source: Path("/usr/share/backgrounds/discovery/night-ocean.jpg"),\n)\n' > "$T/home/al/.config/cosmic/com.system76.CosmicBackground/v1/output.eDP-1"
printf '(\n    output: "all",\n    source: Path("/usr/share/backgrounds/cosmic/system76-cosmic-dark.png"),\n)\n' > "$T/usr/share/cosmic/com.system76.CosmicBackground/v1/all"
printf '[options]\nColor\nInclude = /etc/pacman.d/discovery-options.conf\n' > "$T/etc/pacman.conf"; run; run
check "only Discovery's wallpapers: COSMIC's are removed and kept out, its default points at Aurora" '[ ! -e "$T/usr/share/backgrounds/cosmic" ] && [ "$(grep -c "^NoExtract = usr/share/backgrounds/cosmic/\*" "$T/etc/pacman.conf")" = 1 ] && grep -q "Color" "$T/etc/pacman.conf" && grep -q "discovery/aurora.jpg" "$T/usr/share/cosmic/com.system76.CosmicBackground/v1/all" && grep -q "^NoExtract = usr/share/backgrounds/cosmic" iso/airootfs/usr/share/discovery/defaults/pacman.conf'
check "a desktop that used a retired wallpaper gets Aurora" 'grep -q "discovery/aurora.jpg" "$T/home/al/.config/cosmic/com.system76.CosmicBackground/v1/output.eDP-1"'
mkdir -p "$T/usr/share/applications"; printf '[Desktop Entry]\nName=Manage Printing\nExec=xdg-open http://localhost:631/\n' > "$T/usr/share/applications/org.cups.manage.desktop"; run; run
check "Manage Printing is left out of the app list, whatever its file is called" 'grep -qx Hidden=true "$T/usr/local/share/applications/org.cups.manage.desktop"'
printf '[Desktop Entry]\nName=Qt V4L2 test Utility\nNoDisplay=false\nExec=qv4l2\n' > "$T/usr/share/applications/qv4l2.desktop"; mkdir -p "$T/usr/local/share/applications"; cp iso/airootfs/usr/local/share/applications/qv4l2.desktop "$T/usr/local/share/applications/"; run; run
check "what is left out of the app list is left out of the launcher too, which reads the package's own file" '[ "$(grep -c "^NoDisplay=true$" "$T/usr/share/applications/qv4l2.desktop")" = 1 ] && ! grep -q "NoDisplay=false" "$T/usr/share/applications/qv4l2.desktop" && grep -qx "Exec=qv4l2" "$T/usr/share/applications/qv4l2.desktop"'
check "every tool left out is looked after when its package brings it back" 'for f in iso/airootfs/usr/local/share/applications/*.desktop; do grep -q "^Hidden=true" "$f" && { grep -qx "Target = usr/share/applications/${f##*/}" iso/airootfs/usr/share/libalpm/hooks/95-discovery-icon-themes.hook || exit 1; }; done; true'
check "the first sign-in screen shows Aurora: its picture is there, for the usual names of screens" 'f=iso/airootfs/etc/skel/.local/state/cosmic/com.system76.CosmicBackground/v1/wallpapers; grep -q "\"eDP-1\"" "$f" && grep -q "\"HDMI-A-1\"" "$f" && for p in $(sed -n "s/.*Path(\"\(.*\)\").*/\1/p" "$f" | sort -u); do [ -s "iso/airootfs$p" ] || exit 1; done'
check "the default wallpaper for new accounts is shipped" 'f=$(sed -n "s/.*Path(\"\(.*\)\").*/\1/p" iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicBackground/v1/all); [ -s "iso/airootfs$f" ]'
check "new accounts' Zen profile is marked as this install's, so Zen uses it instead of making its own" 'grep -qx "LastPlatformDir=/app/zen" iso/airootfs/etc/skel/.var/app/app.zen_browser.zen/config/zen/discovery.default/compatibility.ini'
check "new accounts get Discovery's Zen settings written into whatever Zen profile they use" '[ -e iso/airootfs/etc/skel/.local/state/discovery/zen-defaults ]'
check "Zen keeps the Extensions button in its toolbar" 'grep -q "pref(\"extensions.unifiedExtensions.button.always_visible\", true);" iso/airootfs/usr/share/discovery/zen/discovery.js'
check "Zen asks where to save every download" 'grep -q "pref(\"browser.download.useDownloadDir\", false);" iso/airootfs/usr/share/discovery/zen/discovery.js'
check "Zen gets uBlock Origin on new installs" 'python3 -c "import json,sys; p=json.load(open(sys.argv[1]))[\"policies\"][\"ExtensionSettings\"]; assert \"uBlock0@raymondhill.net\" in p" iso/airootfs/var/lib/flatpak/extension/app.zen_browser.zen.systemconfig/x86_64/stable/policies/policies.json'
H="$T/var/lib/discovery-handy/app/usr/lib/Handy/resources"; mkdir -p "$H"
printf white > "$H/tray_idle.png"; printf pink > "$H/handy.png"; printf white-rec > "$H/tray_recording.png"; printf keep > "$T/precious"; ln -s "$T/precious" "$H/recording.png"; run
check "Handy's tray picture turns white, and a link inside the download is never written through" '[ "$(cat "$H/handy.png")" = white ] && [ "$(cat "$T/precious")" = keep ]'
mkdir -p "$T/etc/plymouth"; printf '[Daemon]\nTheme=discovery-koi\nShowDelay=0\n' > "$T/etc/plymouth/plymouthd.conf"; run; run
check "unlock screens drawn at the screen's own pixels, once, keeping the chosen design" '[ "$(grep -c "^DeviceScale=1$" "$T/etc/plymouth/plymouthd.conf")" = 1 ] && grep -qx "Theme=discovery-koi" "$T/etc/plymouth/plymouthd.conf" && grep -qx "DeviceScale=1" iso/airootfs/usr/share/discovery/target/etc/plymouth/plymouthd.conf'
# Build 5.85: browsers from Flathub can read udev's notes, so web pages see game controllers.
G="$T/gp"; mkdir -p "$G/bin" "$G/ov"
printf '#!/bin/sh\necho "$*" >> "%s/flatpak.log"\nexit 0\n' "$G" > "$G/bin/flatpak"; chmod 755 "$G/bin/flatpak"
printf '[Context]\nfilesystems=!/run/udev;\n' > "$G/ov/com.brave.Browser"
gp() { PATH="$G/bin:$PATH" DISCOVERY_FLATPAK_OVERRIDES="$G/ov" sh iso/airootfs/usr/lib/discovery/bin/browser-gamepads; }
gp
check "Zen and Firefox may read udev's notes about controllers (read-only, for every account)" 'grep -qx "override --system --filesystem=/run/udev:ro app.zen_browser.zen" "$G/flatpak.log" && grep -qx "override --system --filesystem=/run/udev:ro org.mozilla.firefox" "$G/flatpak.log"'
check "a browser that had it taken away by hand keeps it that way" '! grep -q com.brave.Browser "$G/flatpak.log"'
# The per-app override would take precedence over an explicit global denial.
: > "$G/flatpak.log"; printf '[Context]\nfilesystems=xdg-download:ro;!/run/udev;\n' > "$G/ov/global"; gp
check "a global gamepad filesystem denial is not replaced by per-browser grants" '[ ! -s "$G/flatpak.log" ]'
: > "$G/flatpak.log"; printf '[Context]\nfilesystems=!host:reset;\n' > "$G/ov/global"; gp
check "a global reset of inherited filesystem permissions is respected" '[ ! -s "$G/flatpak.log" ]'
rm "$G/ov/global"
: > "$G/flatpak.log"; printf '[Context]\nfilesystems=!host:reset;\n' > "$G/ov/org.mozilla.firefox"; gp
check "a per-browser reset is respected without affecting other browsers" '! grep -q org.mozilla.firefox "$G/flatpak.log" && grep -q app.zen_browser.zen "$G/flatpak.log"'
rm "$G/ov/org.mozilla.firefox"
check "the controller service is switched on for installed systems and upgrades" 'grep -qx discovery-browser-gamepads.service iso/airootfs/usr/share/discovery/enable-units.txt'
# Build 5.186: a laptop's graphics card is for games; a desktop that already draws on its card stays as it is.
S="$T/second"; mkdir -p "$S/sys" "$S/pci/0000:00:02.0" "$S/pci/0000:03:00.0" "$S/drivers/i915" "$S/drivers/amdgpu" "$S/drivers/nvidia"
printf '#!/bin/sh\n[ "$1" = /dev/dri/card1 ]\n' > "$S/check-amdgpu"; chmod 755 "$S/check-amdgpu"
started_on() { # card, its place, its driver
    rm -rf "$S/sys"; mkdir -p "$S/sys/$1" "$S/sys/$1-eDP-1" "$S/pci/$2"; ln -s "$S/pci/$2" "$S/sys/$1/device"; ln -sfn "$S/drivers/$3" "$S/pci/$2/driver"; echo 1 > "$S/pci/$2/boot_vga"
}
second() { DISCOVERY_DRM="$S/sys" DISCOVERY_DISCRETE="$S/check" DISCOVERY_PAUSE=0 sh iso/airootfs/usr/lib/discovery/bin/second-graphics; }
started_on card0 0000:00:02.0 i915
check "a laptop that starts on Intel's built-in graphics hands games to its graphics card" second
started_on card0 0000:04:00.0 amdgpu
check "one that starts on AMD's built-in graphics does too" second
started_on card1 0000:03:00.0 amdgpu
check "a desktop that starts on its Radeon card keeps Steam there" '! second'
started_on card1 0000:03:00.0 nvidia
check "a desktop that starts on its NVIDIA card keeps Steam there" '! second'
rm -rf "$S/sys"; mkdir "$S/sys"
check "without a graphics chip to go by nothing changes" '! second'
# Build 5.99: Flatpak GTK apps may read ~/.config/gtk-4.0 (the look's colours).
: > "$G/flatpak.log"
fl() { PATH="$G/bin:$PATH" DISCOVERY_FLATPAK_OVERRIDES="$G/ov" sh iso/airootfs/usr/lib/discovery/bin/flatpak-look; }
fl
check "Flatpak apps may read the GTK 4 look, read-only, for every account" 'grep -qx "override --system --filesystem=xdg-config/gtk-4.0:ro --filesystem=xdg-config/gtk-3.0:ro" "$G/flatpak.log"'
: > "$G/flatpak.log"; printf '[Context]\nfilesystems=!xdg-config/gtk-4.0;\n' > "$G/ov/global"; fl
check "a computer where it was taken away by hand keeps it that way" '[ ! -s "$G/flatpak.log" ]'
: > "$G/flatpak.log"; printf '[Context]\nfilesystems=!xdg-config/gtk-3.0;\n' > "$G/ov/global"; fl
check "a hand-denied GTK 3 folder is not granted again" '[ ! -s "$G/flatpak.log" ]'
: > "$G/flatpak.log"; printf '[Context]\nfilesystems=xdg-config/another:ro;!xdg-config;\n' > "$G/ov/global"; fl
check "a hand-denied config folder is not granted through its children" '[ ! -s "$G/flatpak.log" ]'
check "the look service is switched on for installed systems and upgrades" 'grep -qx discovery-flatpak-look.service iso/airootfs/usr/share/discovery/enable-units.txt'
check "Zen's accent is Moonglass Selenite's periwinkle" 'grep -q "pref(\"zen.theme.accent-color\", \"#b4c0ff\");" iso/airootfs/usr/share/discovery/zen/discovery.js'
# Open WebUI no longer starts at sign-in (5.94); the offline library helper stays.
W="$T/etc/systemd/user/default.target.wants"; mkdir -p "$W"
for u in discovery-ai-webui discovery-ai-files discovery-ai-library; do ln -sfn "/usr/lib/systemd/user/$u.service" "$W/$u.service"; done
run
check "Open WebUI and its folder helper no longer start by themselves; the library helper still does" '[ ! -e "$W/discovery-ai-webui.service" ] && [ ! -L "$W/discovery-ai-files.service" ] && [ -L "$W/discovery-ai-library.service" ]'
check "a force-quit Open WebUI stays stopped" 'grep -qx "RestartPreventExitStatus=SIGKILL" iso/airootfs/usr/lib/systemd/user/discovery-ai-webui.service'
check "with AppArmor's switch off, its profiles aren't loaded at a start either" 'grep -qx "ConditionPathExists=!/etc/discovery/apparmor-off" iso/airootfs/usr/lib/systemd/system/apparmor.service.d/50-discovery-switch.conf'
check "whenever AppArmor's profiles load, the service that sets them to watch-only comes along" 'grep -qx "Wants=discovery-apparmor.service" iso/airootfs/usr/lib/systemd/system/apparmor.service.d/50-discovery-switch.conf'
check "without prepared copies AppArmor loads its profiles its own way" 'grep -qx "ExecStart=/bin/sh -c .*discovery apparmor --start || exec /lib/apparmor/apparmor.systemd reload.*" iso/airootfs/usr/lib/systemd/system/apparmor.service.d/50-discovery-switch.conf'
check "Ollama gives way to the desktop and the network" 'grep -qx "Nice=5" iso/airootfs/usr/lib/systemd/system/ollama.service.d/discovery-share.conf'
# The login keyring opens at sign-in (5.111): Arch's rule files get the lines once.
P="$T/etc/pam.d"; mkdir -p "$P"
printf '#%%PAM-1.0\n\nauth       required     pam_securetty.so\nauth       requisite    pam_nologin.so\nauth       include      system-local-login\naccount    include      system-local-login\nsession    include      system-local-login\n' > "$P/greetd"
printf '#%%PAM-1.0\n#password optional pam_gnome_keyring.so\npassword include system-auth\n' > "$P/passwd"
printf 'auth include system-local-login\nauth optional pam_gnome_keyring.so\naccount include system-local-login\nsession include system-local-login\n' > "$P/cosmic-greeter"
cp "$P/greetd" "$T/greetd.before"
run; run
check "signing in opens the keyring: after the last auth rule and the last session rule, once" '[ "$(grep -c pam_gnome_keyring "$P/greetd")" = 2 ] && [ "$(sed -n 6p "$P/greetd" | tr -s " ")" = "auth optional pam_gnome_keyring.so # discovery-keyring" ] && tail -1 "$P/greetd" | grep -q "^session .*pam_gnome_keyring.so auto_start  # discovery-keyring$" && diff <(grep -v discovery-keyring "$P/greetd") "$T/greetd.before" >/dev/null'
check "changing the password changes the keyring's too" 'tail -1 "$P/passwd" | grep -q "^password .*optional .*pam_gnome_keyring.so  # discovery-keyring$"'
check "a file that already opens the keyring keeps its own rule; only the missing kind is added" '[ "$(grep -c "^auth.*pam_gnome_keyring" "$P/cosmic-greeter")" = 1 ] && ! grep -q "^auth.*discovery-keyring" "$P/cosmic-greeter" && grep -q "^session .*auto_start  # discovery-keyring" "$P/cosmic-greeter"'
check "a missing rule file is not made" '[ ! -e "$P/login" ]'
check "signing in once opens it with the drive's password, never stopping the sign-in" 'grep -q "^session   optional  pam_exec.so quiet /usr/bin/discovery keyring sign-in-once$" iso/airootfs/etc/pam.d/discovery-sign-in-once && grep -qx "etc/pam.d/discovery-sign-in-once" tools/upgrade-etc.txt && grep -qx gnome-keyring iso/packages.x86_64'
# A full drive, or a program that ends halfway: the rules for signing in stay whole.
printf 'auth required pam_unix.so\nsession required pam_unix.so\n' > "$P/login"; chmod 640 "$P/login"; cp "$P/login" "$T/login"
mkdir -p "$T/full"; printf '#!/bin/bash\n[ $# -gt 0 ] && exec /usr/bin/env -i /bin/cat "$@"\nhead -c 20; echo "cat: write error: No space left on device" >&2; exit 1\n' > "$T/full/cat"; chmod +x "$T/full/cat"
check "sign-in rules are never left half written" '! PATH="$T/full:$PATH" DISCOVERY_ROOT="$T" bash iso/airootfs/usr/lib/discovery/bin/apply-defaults 2>/dev/null && cmp -s "$T/login" "$P/login" && [ -z "$(ls "$P"/*.discovery-new 2>/dev/null)" ]'
check "and are put in once there is room, with the same rights" 'run; grep -q "^auth .*pam_gnome_keyring" "$P/login" && [ "$(stat -c %a "$P/login")" = 640 ]'
echo; echo "All $pass checks passed."
