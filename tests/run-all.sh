#!/usr/bin/env bash
# Runs every check that does not need a real Arch system. Needs root for the
# ones that use scratch disks (they stay inside temporary folders).
#
# After compiling, four groups run at the same time: the programs' own tests,
# and three of scripts that mostly wait for drives. As root each group has its
# own view of what is mounted, with a /tmp of its own in memory. (Seeing each
# other's scratch drives, one could keep an old copy of another's drive open.)
# shellcheck disable=SC2013
set -euo pipefail
cd "$(dirname "$0")/.."

# ------------------------------------------------------------------ the groups

# A title, then the last line of what follows; all of it when that fails.
part() {
    local title="$1" from=$EPOCHSECONDS log
    shift
    log="$(mktemp)"
    echo "== $title"
    if "$@" > "$log" 2>&1; then { [ "$1" = unit ] && cat "$log"; } || grep . "$log" | tail -n1; rm -f "$log"
    else tail -n60 "$log"; echo "  FAILED: $title"; rm -f "$log"; exit 1; fi
    echo "  ($((EPOCHSECONDS - from)) s)"
}
unit() {
    local log; log="$(mktemp)"
    cargo test --workspace --locked --quiet > "$log" 2>&1 || { grep -E "FAILED|panicked|error" -A3 "$log"; exit 1; }
    grep -E "^test result" "$log"
}
# The pages once more with none of this computer's fonts, as where the ISO is
# built: words are wider there, and 5.157 was stopped by it after its merge.
looks_without_fonts() {
    local log; log="$(mktemp)"
    FONTCONFIG_FILE="$PWD/tests/no-fonts.conf" cargo test --workspace --locked --quiet looks > "$log" 2>&1 || { grep -E "FAILED|squeezed|runs out|panicked|error" -A3 "$log"; exit 1; }
    echo "  ok"
}
# And all of them without the files build.sh doesn't copy, which aren't there
# where the ISO is built (5.158 was stopped by a test that read a file of the
# image, after its merge).
unit_from_the_copy() {
    unshare -m true 2>/dev/null || { echo "  (needs root, skipped)"; return 0; }
    local log; log="$(mktemp)"
    # shellcheck disable=SC2016
    unshare -m bash -c 'for d in iso tests tools docs .github; do mount -t tmpfs none "$d"; done; exec cargo test --workspace --locked --quiet' > "$log" 2>&1 || { grep -E "FAILED|panicked|error" -A3 "$log"; exit 1; }
    echo "  ok"
}
group_programs() {
    part "unit tests" unit
    part "the looks without this computer's fonts" looks_without_fonts
    part "the unit tests from what the ISO build copies" unit_from_the_copy
    # With an empty home and no programs to start. PRESSING=20 goes on for longer.
    # As released: a debug build stops at things that do no harm.
    part "pressing everything: thousands of random presses in Local AI" \
        cargo test --profile pressing --quiet --locked -p local-ai -- --ignored pressing_everything
}
group_drives() {
    part "updates, going back, clean-up (scratch Btrfs)" bash tests/versions.sh target/debug/discovery
    part "starting that stops part way (scratch Btrfs, a drive a power cut damaged)" bash tests/start-problem.sh
    part "installer disk work (scratch devices)" bash tests/install.sh target/debug/discovery-installer
    part "bringing files back from a backup (scratch drives, a spoiled backup)" bash tests/bring-back.sh target/debug/discovery target/debug/discovery-installer
    part "dividing up drives (image files, a real Windows filesystem)" bash tests/disk.sh target/debug/discovery-installer
}
# Every third step here; without --every it stops at each one.
group_cuts() {
    part "a power cut or a kill at every step of an update, first half" python3 tests/power-cut.py target/debug/discovery --every 3 --part 1/2
    part "zip and tar files" bash tests/archives.sh
    part "fonts" bash tests/fonts.sh
    part "Power Saver on battery" bash tests/power.sh
    part "moving AI models preserves the original if verification fails" bash tests/model-move.sh
    part "memory settings for compressed memory" bash tests/memory.sh
    part "apps set up in the background (stand-in programs)" bash tests/setup-queue.sh target/debug/discovery
    # (On a real drive: one of its checks stops a copy halfway, and memory is too quick for that.)
    part "the offline app drive (a small store of its own, real Flatpak)" env TMPDIR=/var/tmp bash tests/app-drive.sh target/debug/discovery
    part "upgrade file (rehearsed as a normal user)" upgrade_file
    part "upgrade from GitHub Releases (a pretend GitHub, rehearsed as a normal user)" as_a_person bash tests/online-upgrade.sh target/debug/discovery
}
upgrade_file() {
    local up
    # shellcheck disable=SC2012  # our own file names
    up="$(ls -t out/discovery-upgrade-build*.tar.gz 2>/dev/null | head -n1 || true)"
    if [ -z "$up" ] || [ ! -x target/release/discovery ]; then echo "  no upgrade file in out/ (bash tools/make-upgrade.sh), skipped"
    else as_a_person bash tests/upgrade.sh "$up" target/release/discovery; fi
}
as_a_person() {
    if [ "$(id -u)" != 0 ]; then "$@"
    elif [ -n "${SUDO_USER:-}" ]; then sudo -u "$SUDO_USER" "$@"
    else echo "  run as yourself to include it ($*)"; fi
}
group_waiting() {
    part "a power cut or a kill at every step of an update, second half" python3 tests/power-cut.py target/debug/discovery --every 3 --part 2/2
}
if [ "${1:-}" = --group ]; then
    if [ "$(id -u)" = 0 ] && [ "$2" != programs ]; then mount -t tmpfs -o mode=1777,size=8G none /tmp; export TMPDIR=/tmp; fi
    "group_$2"
    exit 0
fi

# ------------------------------------------------------------------ quick ones first

echo "== the programs compile from what the ISO build copies"
# build.sh compiles from a copy holding only Cargo.toml, Cargo.lock, crates,
# vendor, data, assets and keys: nothing else may be compiled in.
if grep -rnE 'include_(str|bytes)!\("(\.\./)+(iso|tools|tests|docs|\.github)/' crates --include='*.rs'; then
    echo "  the lines above build in a file the ISO build does not have (read it at run time instead)"; exit 1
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
echo "== compiling"
cargo test --workspace --locked --quiet --no-run
cargo build --locked --quiet
cargo test --profile pressing --quiet --locked -p local-ai --no-run
echo "  ok"

# ------------------------------------------------------------------ the rest

logs="$(mktemp -d)"
names=(programs drives cuts waiting)
alone=(); if unshare -m true 2>/dev/null; then alone=(unshare -m); fi
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; rm -rf "$logs"' EXIT
for g in "${names[@]}"; do
    "${alone[@]}" bash "$0" --group "$g" > "$logs/$g" 2>&1 & pids+=($!)
done
bad=""
for i in "${!names[@]}"; do
    wait "${pids[i]}" || bad+=" ${names[i]}"
    cat "$logs/${names[i]}"
done
[ -z "$bad" ] || { echo "Failed:$bad (the lines above say which)"; exit 1; }
