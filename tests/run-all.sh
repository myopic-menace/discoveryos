#!/usr/bin/env bash
# Runs every check that does not need a real Arch system. Needs root for the
# two that use scratch disks (they stay inside temporary folders).
# shellcheck disable=SC2013
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== unit tests"
cargo test --workspace --locked --quiet > /tmp/discovery-unit.log 2>&1 || { grep -E "FAILED|panicked|error" /tmp/discovery-unit.log; exit 1; }
# The pages once more with none of this computer's fonts, as where the ISO is
# built: words are wider there, and 5.157 was stopped by it after its merge.
FONTCONFIG_FILE="$PWD/tests/no-fonts.conf" cargo test --workspace --locked --quiet looks > /tmp/discovery-looks.log 2>&1 || { grep -E "FAILED|squeezed|runs out|panicked|error" /tmp/discovery-looks.log; exit 1; }
grep -E "^test result" /tmp/discovery-unit.log
cargo build --quiet
echo "== pressing everything: thousands of random presses in Local AI"
# With an empty home and no programs to start. PRESSING=20 goes on for longer.
# As released: a debug build stops at things that do no harm.
cargo test --release --quiet --locked -p local-ai -- --ignored pressing_everything > /tmp/discovery-pressing.log 2>&1 || { grep -vE '^$' /tmp/discovery-pressing.log | head -40; exit 1; }
echo "  ok"
echo "== the programs compile from what the ISO build copies"
# build.sh compiles from a copy holding only Cargo.toml, Cargo.lock, crates,
# vendor, data, assets and keys: nothing else may be compiled in.
if grep -rnE 'include_(str|bytes)!\("(\.\./)+(iso|tools|tests|docs|\.github)/' crates --include='*.rs'; then
    echo "  the lines above build in a file the ISO build does not have (read it at run time instead)"; exit 1
fi
echo "  ok"
# And their tests run there too, without the rest (5.158 was stopped by one
# that read a file of the image, after its merge).
if unshare -m true 2>/dev/null; then
    # shellcheck disable=SC2016
    unshare -m bash -c 'for d in iso tests tools docs .github; do mount -t tmpfs none "$d"; done; exec cargo test --workspace --locked --quiet' > /tmp/discovery-copy.log 2>&1 || { grep -E "FAILED|panicked|error" /tmp/discovery-copy.log; exit 1; }
else
    echo "  (their tests without the image's files need root, skipped)"
fi
echo "  ok"
echo "== every window takes its colours from style.rs (the Moonglass look, docs/DESIGN.md)"
# Screens may not type colours of their own; drawings (icons, art, the sky) may.
if grep -nE 'from_rgba?8?\(|Color \{ r:|Color::(BLACK|WHITE)\b' crates/discovery-installer/src/{ui,ask,apk,foreign,repair}.rs crates/discovery-installer/src/ui/*.rs; then
    echo "  the lines above use a colour of their own: add it to style.rs and use it from there"; exit 1
fi
if grep -nE '\.scrollable\(|[^_]scrollable\(' crates/discovery-installer/src/{ui,ask,apk,foreign}.rs crates/discovery-installer/src/ui/*.rs | grep -v 'style::scroll' | grep -v 'Direction::Horizontal' | grep -vE '^\S+:\s*//' | grep -vE 'use iced|widget::\{' ; then
    echo "  the lines above make a scroll area without style::scroll"; exit 1
fi
echo "  ok"
echo "== files an installed system needs are in the source"
for f in etc/mkinitcpio.d/linux.preset etc/initcpio/post/discovery-publish etc/plymouth/plymouthd.conf etc/pacman.d/hooks/10-discovery-guard.hook; do
    [ -f "iso/airootfs/usr/share/discovery/target/$f" ] || { echo "  missing: iso/airootfs/usr/share/discovery/target/$f"; exit 1; }
done
echo "  ok"
echo "== package hooks can run while the ISO is built"
for h in iso/airootfs/usr/share/libalpm/hooks/*.hook iso/airootfs/etc/pacman.d/hooks/*.hook; do
    [ -f "$h" ] || continue
    if grep -Eq '^[[:space:]]*When[[:space:]]*=[[:space:]]*PreTransaction' "$h"; then echo "  $h runs before package changes; it belongs in iso/airootfs/usr/share/discovery/target/etc/pacman.d/hooks"; exit 1; fi
done
for h in 15-discovery-unlock.hook zz-discovery-lock.hook zzz-discovery-lock-startup.hook; do
    [ -f "iso/airootfs/usr/share/discovery/target/etc/pacman.d/hooks/$h" ] || { echo "  missing: iso/airootfs/usr/share/discovery/target/etc/pacman.d/hooks/$h"; exit 1; }
    grep -qx "etc/pacman.d/hooks/$h" tools/upgrade-etc.txt || { echo "  etc/pacman.d/hooks/$h is not in tools/upgrade-etc.txt"; exit 1; }
done
echo "  ok"
# The startup partition is locked again by the very last hook: it must sort
# after the Secure Boot signing hook (zz-sbctl.hook), which writes there.
last="$(printf '%s\n' zz-sbctl.hook iso/airootfs/usr/share/discovery/target/etc/pacman.d/hooks/*.hook | sed 's|.*/||' | LC_ALL=C sort | tail -n1)"
[ "$last" = zzz-discovery-lock-startup.hook ] || { echo "  the startup partition would be locked before $last runs"; exit 1; }
echo "  ok"
echo "== sudo can read its settings files"
# One file sudo cannot read stops sudo for everyone. Each must end up in new
# installs (with its mode in profiledef.sh) and, when new, in upgrades.
for f in iso/airootfs/etc/sudoers.d/*; do
    n="${f##*/}"
    case "$n" in *.*|*~) echo "  $n: sudo skips names with a dot or a tilde"; exit 1 ;; esac
    grep -q "\[\"/etc/sudoers.d/$n\"\]=\"0:0:440\"" iso/profiledef.sh || { echo "  $n has no 0:0:440 line in iso/profiledef.sh"; exit 1; }
    [ -z "$(tail -c1 "$f")" ] || { echo "  $n does not end with a new line"; exit 1; }
    if command -v visudo >/dev/null; then visudo -cf "$f" >/dev/null || { echo "  sudo cannot read $n"; exit 1; }; fi
done
grep -qx 'Defaults pwfeedback' iso/airootfs/etc/sudoers.d/20-discovery-password-dots || { echo "  the password dots line is gone"; exit 1; }
grep -qx 'etc/sudoers.d/20-discovery-password-dots' tools/upgrade-etc.txt || { echo "  the password dots file is not in tools/upgrade-etc.txt"; exit 1; }
# An upgrade file brings the unlock design picker without its "program" mark
# (only the ISO build sets it): the startup image must not depend on it.
if ! grep -q '\[\[ -f /usr/lib/discovery/initrd/unlock-pick \]\]' iso/airootfs/usr/lib/initcpio/install/discovery \
    || ! grep -q 'chmod 755 .*BUILDROOT/usr/lib/discovery/initrd/unlock-pick' iso/airootfs/usr/lib/initcpio/install/discovery; then
    echo "  the unlock design picker would be left out of the startup image after an upgrade"; exit 1
fi
command -v visudo >/dev/null || echo "  visudo not installed, sudo's own reading of its files skipped"
echo "  ok"
echo "== service lists agree"
for u in $(grep '^enable ' iso/airootfs/usr/lib/systemd/system-preset/50-discovery.preset | awk '{print $2}'); do
    grep -qx "$u" iso/airootfs/usr/share/discovery/enable-units.txt || { echo "  $u is in the live preset but not the installed list"; exit 1; }
done
for u in $(grep -o 'discovery-[a-z-]*\.\(service\|timer\)' iso/airootfs/usr/share/discovery/enable-units.txt); do
    [ -f "iso/airootfs/usr/lib/systemd/system/$u" ] || { echo "  $u is enabled but has no unit file"; exit 1; }
done
echo "  ok"
echo "== shell scripts"
if command -v shellcheck >/dev/null; then
    shellcheck build.sh tests/*.sh tools/jellyfin-holyarrs/*.sh iso/profiledef.sh iso/airootfs/usr/lib/discovery/bin/* \
        iso/airootfs/usr/share/discovery/target/etc/initcpio/post/discovery-publish \
        iso/airootfs/usr/lib/systemd/system-sleep/* iso/airootfs/usr/lib/NetworkManager/dispatcher.d/*
    shellcheck -s bash -e SC2148 iso/airootfs/usr/lib/initcpio/install/discovery iso/airootfs/etc/profile.d/discovery.sh
    shellcheck -s bash -e SC2148 iso/airootfs/usr/share/bash-completion/completions/discovery
    bash -n iso/airootfs/usr/share/discovery/bashrc
    echo "  ok"
else
    echo "  shellcheck not installed, skipped"
fi
echo "== Local AI code checker exit status"
python3 tests/local-ai-check-exit.py | tail -1
echo "== the ISO build takes the ISO it made"
bash tests/iso-pick.sh | tail -1
echo "== Local AI code checker output size"
python3 tests/local-ai-check-output.py | tail -1
echo "== defaults script"
bash tests/defaults.sh | tail -1
echo "== dev boxes"
bash tests/boxes.sh | tail -1
echo "== Local AI negative expected values"
python3 tests/local-ai-check-signed.py | tail -1
echo "== Local AI literal call claims"
python3 tests/local-ai-check-literal.py | tail -1
echo "== Android app files"
bash tests/android.sh | tail -1
echo "== zip and tar files"
bash tests/archives.sh | tail -1
bash tests/fonts.sh | tail -1
echo "== Power Saver on battery"
bash tests/power.sh | tail -1
echo "== moving AI models preserves the original if verification fails"
bash tests/model-move.sh | tail -1
echo "== memory settings for compressed memory"
bash tests/memory.sh | tail -1
echo "== apps set up in the background (stand-in programs)"
bash tests/setup-queue.sh target/debug/discovery | tail -1
echo "== the offline app drive (a small store of its own, real Flatpak)"
bash tests/app-drive.sh target/debug/discovery | tail -1
echo "== updates, going back, clean-up (scratch Btrfs)"
bash tests/versions.sh target/debug/discovery | tail -1
echo "== a year of updates, and drives that fill up (scratch Btrfs)"
bash tests/year.sh target/debug/discovery | tail -1
echo "== starting that stops part way (scratch Btrfs, a drive a power cut damaged)"
bash tests/start-problem.sh | tail -1
echo "== a power cut or a kill at every step of the same (scratch Btrfs, a few minutes)"
# Every third step here; without --every it stops at each one.
python3 tests/power-cut.py target/debug/discovery --every 3 | tail -1
echo "== installer disk work (scratch devices)"
bash tests/install.sh target/debug/discovery-installer | tail -1
echo "== bringing files back from a backup (scratch drives, a spoiled backup)"
bash tests/bring-back.sh target/debug/discovery target/debug/discovery-installer | tail -1
echo "== dividing up drives (image files, a real Windows filesystem)"
bash tests/disk.sh target/debug/discovery-installer | tail -1
echo "== upgrade file (rehearsed as a normal user)"
# shellcheck disable=SC2012  # our own file names
up="$(ls -t out/discovery-upgrade-build*.tar.gz 2>/dev/null | head -n1 || true)"
if [ -n "$up" ] && [ -x target/release/discovery ]; then
    if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ]; then
        sudo -u "$SUDO_USER" bash tests/upgrade.sh "$up" target/release/discovery | tail -1
    elif [ "$(id -u)" != 0 ]; then
        bash tests/upgrade.sh "$up" target/release/discovery | tail -1
    else
        echo "  run as yourself to include it (bash tests/upgrade.sh $up target/release/discovery)"
    fi
else
    echo "  no upgrade file in out/ (bash tools/make-upgrade.sh), skipped"
fi
echo "== upgrade from GitHub Releases (a pretend GitHub, rehearsed as a normal user)"
if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ]; then
    sudo -u "$SUDO_USER" bash tests/online-upgrade.sh target/debug/discovery | tail -1
elif [ "$(id -u)" != 0 ]; then
    bash tests/online-upgrade.sh target/debug/discovery | tail -1
else
    echo "  run as yourself to include it (bash tests/online-upgrade.sh target/debug/discovery)"
fi
