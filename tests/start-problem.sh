#!/usr/bin/env bash
# What the startup image does when starting stops (start-problem), on a
# scratch Btrfs: it puts right a drive whose last writes a power cut
# damaged, leaves every other drive alone, and restarts a version on trial.
# Needs root and btrfs-progs. Nothing outside the scratch folder is touched.
# shellcheck disable=SC2016,SC2034,SC2059,SC2086,SC2317,SC2329
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
for tool in mkfs.btrfs btrfs losetup python3; do
  command -v "$tool" >/dev/null || { echo "  skipped: $tool is not installed here"; exit 0; }
done
T="$(mktemp -d /tmp/discovery-start-test.XXXXXX)"
pass=0
ok() { pass=$((pass + 1)); printf '  ok   %s\n' "$1"; }
check() { if eval "$2"; then ok "$1"; else printf '  FAIL %s   [%s]\n' "$1" "$2"; cat "$T/out" 2>/dev/null; exit 1; fi; }
cleanup() {
  umount "$T/m" 2>/dev/null || true
  for i in "$T"/*.img; do losetup -j "$i" 2>/dev/null | cut -d: -f1 | xargs -r -n1 losetup -d || true; done
  rm -rf "$T"
}
trap cleanup EXIT
mkdir -p "$T/m" "$T/bin" "$T/uuid" "$T/sys/firmware/efi/efivars"
# The system's own programs, as far as they say what was asked of them.
printf '#!/bin/sh\necho "$*" >> "%s/asked"\n' "$T" > "$T/bin/systemctl"
printf '#!/bin/sh\n' > "$T/bin/plymouth"
printf '#!/bin/sh\necho "slept $1" >> "%s/asked"\n' "$T" > "$T/bin/sleep"
chmod 755 "$T"/bin/*

# A drive whose power went just after something was written to it for certain.
truncate -s 1G "$T/d.img"; mkfs.btrfs -q "$T/d.img"
L="$(losetup -f --show "$T/d.img")"; mount -o noatime "$L" "$T/m"
echo "Dear Ann" > "$T/m/letter"; sync -f "$T/m"
for n in $(seq 50); do echo "$n" > "$T/m/last"; sync "$T/m/last"; done
cp "$T/d.img" "$T/cut.img"
umount "$T/m"; losetup -d "$L"
cp "$T/cut.img" "$T/bad.img"
python3 "$HERE/tests/damage-btrfs.py" log "$T/bad.img" >/dev/null
opens() { # IMAGE: does it open as usual?
  local l r=0; l="$(losetup -f --show "$1")"
  mount -o noatime "$l" "$T/m" 2>/dev/null && [ "$(cat "$T/m/letter")" = "Dear Ann" ] && umount "$T/m" || r=1
  losetup -d "$l"; return $r
}
run() { # IMAGE INPUT: the screen, with this drive and these keys
  rm -f "$T/asked" "$T/uuid/x"; local l; l="$(losetup -f --show "$1")"; ln -s "$l" "$T/uuid/x"
  echo "rd.luks.name=u=discovery root=UUID=x rootflags=subvol=@sys/1 rw quiet" > "$T/cmdline"
  printf "$2" | env PATH="$T/bin:$PATH" DISCOVERY_SYS="$T/sys" DISCOVERY_RUN="$T/run" DISCOVERY_CMDLINE="$T/cmdline" DISCOVERY_BY_UUID="$T/uuid" \
    ${SHELL_TO_TRY:-bash} "$HERE/iso/airootfs/usr/lib/discovery/initrd/start-problem" > "$T/out" 2>&1 || true
  losetup -d "$l"
}
try() {
  rm -rf "$T/run"; mkdir -p "$T/run"; rm -f "$T"/sys/firmware/efi/efivars/*
  cp "$T/bad.img" "$T/one.img"
  check "the damage is real: the drive does not open" '! opens "$T/one.img"'
  run "$T/one.img" ''
  check "it is put right and starting goes on, with nothing asked" 'grep -q "put right" "$T/out" && ! grep -q "Press Enter" "$T/out" && grep -q "default" "$T/asked"'
  check "the drive opens again, with the files on it" 'opens "$T/one.img"'
  cp "$T/bad.img" "$T/one.img"; run "$T/one.img" '\n'
  check "once per start: a second time it asks" 'grep -q "Press Enter" "$T/out" && ! opens "$T/one.img"'
  rm -rf "$T/run"; mkdir -p "$T/run"
  cp "$T/cut.img" "$T/one.img"; was="$(sha256sum < "$T/one.img")"
  run "$T/one.img" 'r\n'
  check "a drive that opens keeps its last writes" 'grep -q "Press Enter" "$T/out" && btrfs inspect-internal dump-super "$T/one.img" | grep -q "^log_root"'
  check "r restarts" 'grep -qx reboot "$T/asked"'
  truncate -s 50M "$T/other.img"; run "$T/other.img" '\n'
  check "a drive with something else on it is left alone" '[ "$(tr -d "\0" < "$T/other.img" | wc -c)" = 0 ] && grep -q "space\|Space" "$T/out"'
  printf '\006\0\0\0' > "$T/sys/firmware/efi/efivars/LoaderBootCountPath-4a67"
  printf '/EFI/Linux/discovery-20270102.030000+2-1.efi' | iconv -t UTF-16LE >> "$T/sys/firmware/efi/efivars/LoaderBootCountPath-4a67"
  run "$T/other.img" ''
  check "a version on trial restarts by itself when nobody answers" 'grep -q "restarts by itself" "$T/out" && grep -qx reboot "$T/asked"'
  run "$T/other.img" '\n'
  check "and goes on when somebody does" 'grep -q default "$T/asked" && ! grep -qx reboot "$T/asked"'
}
try
if command -v busybox >/dev/null; then
  echo "  -- as in the startup image (busybox)"
  SHELL_TO_TRY="busybox sh" try
fi
echo "All $pass checks passed."
