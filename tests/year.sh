#!/usr/bin/env bash
# A year of DiscoveryOS on scratch Btrfs drives, in under a minute: 52 weekly
# updates with three months away in the middle, deleted files on a drive
# that is short of room, an update on a small full drive, and a drive that was
# once full. Needs root. Touches nothing outside its own temporary folder.
# shellcheck disable=SC2016,SC2034,SC2012,SC2015,SC2086,SC2329,SC2317
set -euo pipefail
BIN="$(readlink -f "${1:-$(dirname "$0")/../target/debug/discovery}")"
T="$(mktemp -d /tmp/discovery-year.XXXXXX)"
ok()   { printf '  ok   %s\n' "$1"; }
fail() { printf '  FAIL %s\n' "$1"; exit 1; }
check() { if eval "$2"; then ok "$1"; else fail "$1   [$2]"; fi; }
shut() { umount "$T/top" 2>/dev/null || true; rm -rf "$T/top" "$T/disk.img" "$T/esp" "$T/state" "$T/log" "${T:?}/run"; }
trap 'shut; rm -rf "$T"' EXIT
V1=20260104.090000

# A fresh drive of $1, with one version on it.
drive() {
    shut
    truncate -s "$1" "$T/disk.img"; mkfs.btrfs -q "$T/disk.img"
    mkdir -p "$T"/{top,esp/EFI/Linux,state,log,run}
    mount -o loop,noatime "$T/disk.img" "$T/top"
    for s in @sys "@sys/$V1" @home @home-history; do btrfs subvolume create "$T/top/$s" >/dev/null; done
    mkdir "$T/top/@home/al"
    R="$T/top/@sys/$V1"
    mkdir -p "$R"/etc/{discovery,kernel,pacman.d} "$R"/usr/lib/{systemd,modules/6.12.1-arch1-1,discovery/pacman} "$R"/usr/bin "$R"/boot
    echo "$V1" > "$R/etc/discovery/version"; echo "2026/01/01" > "$R/etc/discovery/pin"
    echo "rd.luks.name=abc=discovery root=UUID=fff rootflags=subvol=@sys/$V1 rw quiet" > "$R/etc/kernel/cmdline"
    echo "Server = old" > "$R/etc/pacman.d/mirrorlist"; echo "# fstab" > "$R/etc/fstab"; echo "[options]" > "$R/etc/pacman.conf"; echo home > "$R/etc/hostname"
    printf 'root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\n' > "$R/etc/passwd"
    printf 'root:!:19000::::::\nal:HASH:19000:0:99999:7:::\n' > "$R/etc/shadow"
    touch "$R/usr/lib/systemd/systemd" "$R/usr/bin/bash" "$R/usr/lib/modules/6.12.1-arch1-1/vmlinuz"
    head -c 9000000 /dev/urandom > "$T/image"; cp "$T/image" "$R/boot/discovery.efi"
    cp "$R/boot/discovery.efi" "$E/discovery-$V1.efi"
    export DISCOVERY_BOOTED="$V1"
}
# Stands in for arch-chroot + pacman + mkinitcpio.
cat > "$T/fake-chroot" <<'FAKE'
#!/usr/bin/env bash
root="$1"; shift
case "$*" in
  "pacman -Su"*)
    for i in $(shuf -i 1-40 -n 8); do head -c 500000 /dev/urandom > "$root/usr/lib/part$i"; done
    echo "$RANDOM" > "$root/etc/setting$((RANDOM % 50))"
    cp "$(dirname "$0")/image" "$root/boot/discovery.efi" ;;
  "mkinitcpio -P") cp "$(dirname "$0")/image" "$root/boot/discovery.efi" ;;
esac
FAKE
chmod +x "$T/fake-chroot"
day="$(date -u -d yesterday +%Y/%m/%d)"; mkdir -p "$T/archive/$day/core/os/x86_64"; touch "$T/archive/$day/core/os/x86_64/core.db"
export DISCOVERY_TOP="$T/top" DISCOVERY_ESP="$T/esp" DISCOVERY_STATE="$T/state" DISCOVERY_LOGDIR="$T/log" DISCOVERY_RUN="$T/run"
export DISCOVERY_NO_MOUNT=1 DISCOVERY_NO_EFI=1 DISCOVERY_CHROOT="$T/fake-chroot" DISCOVERY_ARCHIVE="file://$T/archive" DISCOVERY_LISTS="file://$T/none" DISCOVERY_NEWS_URL="file://$T/none"
E="$T/esp/EFI/Linux"
at() { DISCOVERY_TIME_SHIFT="$1" "${@:2}"; }
count() { ls "$T/top/$1" 2>/dev/null | wc -l; }
room() { btrfs filesystem sync "$T/top"; btrfs subvolume sync -s 1 "$T/top" > /dev/null; btrfs filesystem sync "$T/top"; df --output=avail -m "$T/top" | tail -1 | tr -d ' '; }
left() { btrfs filesystem usage -b "$T/top" | sed -n 's/.*Device unallocated:[[:space:]]*//p'; }

echo "1. 52 weekly updates, with three months away"
drive 20G
H=3600 D=86400 t=0
for week in $(seq 52); do
    [ "$week" != 30 ] || t=$((t + 90 * D))
    begun=$(date +%s%N)
    for d in 0 2 4 6; do
        head -c 200000 /dev/urandom > "$T/top/@home/al/letter$((RANDOM % 30))"
        at $((t + d * D + H)) "$BIN" home-snapshot; at $((t + d * D + 9 * H)) "$BIN" home-snapshot
    done
    at $((t + 2 * D)) env DISCOVERY_WHAT="pacman -S app$week" "$BIN" guard 2>/dev/null
    echo "$week" > "$T/top/@sys/$DISCOVERY_BOOTED/usr/bin/app"; at $((t + 2 * D)) "$BIN" guard --after
    at $((t + 6 * D)) "$BIN" update --latest --force > "$T/out" 2>&1 || { tail -5 "$T/out"; fail "update $week"; }
    X="$(python3 -c "import json;print(json.load(open('$T/state/state.json'))['staged'])")"
    at $((t + 6 * D)) "$BIN" finalize; mv "$E/discovery-$X+3.efi" "$E/discovery-$X.efi"; export DISCOVERY_BOOTED="$X"
    at $((t + 6 * D + H)) "$BIN" cleanup --after-boot
    t=$((t + 7 * D)); took=$((($(date +%s%N) - begun) / 1000000))
    # The same things are there after ten weeks as after a year.
    now="$(count @sys) $(count @undo) $(count @home-history) $(ls "$E" | wc -l) $(stat -c %s "$T/state/state.json")"
    if [ "$week" = 10 ]; then early="$now"; early_took="$took"; fi
done
check "after a year there is as much as after ten weeks: $now, $early then (versions, undo copies, file history, startup images, the record)" 'python3 -c "import sys;a,b=([int(x) for x in s.split()] for s in sys.argv[1:]);sys.exit(any(n>e+2 for n,e in zip(a[:4],b)) or a[4]>b[4]*1.3)" "$now" "$early"'
check "and a week takes no longer: $took ms, $early_took ms then" '[ "$took" -lt $((early_took * 3 + 500)) ]'
check "nothing is left behind in the record's folder" '[ "$(ls "$T/state" | wc -l)" -le 6 ] && [ "$(ls "$T/state/etc-base" | wc -l)" = 0 ]'
check "the running version and the ones before it all start" 'for v in $(ls "$T/top/@sys"); do [ -f "$E/discovery-$v.efi" ] || exit 1; done'

echo "2. Files deleted on a drive that is short of room"
drive 10G
fallocate -l 6G "$T/top/@home/al/film"
for h in $(seq 0 5); do at $((h * H)) "$BIN" home-snapshot; done
fallocate -l 3G "$T/top/@home/al/more"; rm "$T/top/@home/al/film"
check "the room is held by the earlier copies" '[ "$(room)" -lt 1000 ]'
for h in $(seq 6 10); do at $((h * H)) "$BIN" home-snapshot; done
check "the newest copy stays for half a day" '[ "$(count @home-history)" = 1 ]'
for h in $(seq 11 20); do at $((h * H)) "$BIN" home-snapshot; done
check "then the deleted film's 6 GB are back" '[ "$(room)" -gt 6000 ]'
check "and file history goes on" '[ "$(count @home-history)" -gt 2 ]'
# The same at once, when asked for.
fallocate -l 6G "$T/top/@home/al/film"; at $((21 * H)) "$BIN" home-snapshot; rm "$T/top/@home/al/film"
check "held once more" '[ "$(room)" -lt 1000 ]'
# No fresh copy can be made, for a reason that isn't room: the earlier ones are all there is.
mkdir -p "$T/stub"; real="$(command -v btrfs)"
printf '#!/bin/sh\ncase "$*" in "subvolume snapshot -r"*) echo "ERROR: Read-only file system" >&2; exit 1 ;; esac\nexec %s "$@"\n' "$real" > "$T/stub/btrfs"; chmod +x "$T/stub/btrfs"
had="$(count @home-history)"
PATH="$T/stub:$PATH" "$BIN" space free --yes > "$T/out" 2>&1 || true
check "when no fresh copy can be made, the earlier ones stay" 'grep -q "Earlier copies.*not cleared\|but they could not" "$T/out" && [ "$(count @home-history)" = "$had" ]'
"$BIN" space free --yes > "$T/out" 2>&1 || { cat "$T/out"; fail "space free ran"; }
check "Free up space gives it back at once, and keeps a copy of today's files" 'grep -q "Earlier copies of files you changed or deleted: 6.* cleared" "$T/out" && [ "$(room)" -gt 6000 ] && [ "$(count @home-history)" = 1 ]'
check "with plenty of room it leaves file history alone" '"$BIN" home-snapshot; rm "$T/top/@home/al/more"; "$BIN" space free --yes > "$T/out" 2>&1; ! grep -q "Earlier copies of files you" "$T/out"'

echo "3. An update on a drive that older versions have filled"
drive 20G
for n in 1 2 3 4; do
    fallocate -l 2G "$T/top/@sys/$DISCOVERY_BOOTED/usr/lib/big"
    "$BIN" update --latest --force > "$T/out" 2>&1 || { tail -5 "$T/out"; fail "update $n"; }
    X="$(python3 -c "import json;print(json.load(open('$T/state/state.json'))['staged'])")"
    rm "$T/top/@sys/$X/usr/lib/big"
    "$BIN" finalize; mv "$E/discovery-$X+3.efi" "$E/discovery-$X.efi"; export DISCOVERY_BOOTED="$X"
done
fallocate -l $(($(room) - 500))M "$T/top/@home/al/mine"
check "no room for it, and five versions" '[ "$(room)" -lt 1000 ] && [ "$(count @sys)" = 5 ]'
check "older versions make room, and the one before this stays" '"$BIN" update --latest --force > "$T/out" 2>&1 && [ "$(count @sys)" = 3 ]'
"$BIN" update --cancel > /dev/null
fallocate -l $(($(room) - 500))M "$T/top/@home/al/mine2"; sync -f "$T/top"
check "with nothing left to let go of, it says so" '! "$BIN" update --latest --force > "$T/out" 2>&1 && grep -q "less than 5 GB" "$T/out" && [ "$(count @sys)" = 2 ]'
check "the person's files are untouched" '[ -s "$T/top/@home/al/mine" ] && [ -s "$T/top/@home/al/mine2" ]'

echo "4. A drive that was once full"
drive 12G
python3 - "$T/top/@home/al" <<'P'
import os, random, sys
random.seed(1); os.chdir(sys.argv[1]); n = 0
try:
    while True:
        f = os.open(f"f{n}", os.O_CREAT | os.O_WRONLY); os.posix_fallocate(f, 0, 20 << 20); os.close(f); n += 1
except OSError:
    pass
os.sync()
for i in range(n + 1):
    if random.random() < .5 and os.path.exists(f"f{i}"):
        os.unlink(f"f{i}")
P
btrfs filesystem sync "$T/top"; sleep 2
check "half of it is free, and none of that can take small files" '[ "$(room)" -gt 4000 ] && [ "$(left)" -lt 500000000 ]'
"$BIN" space free --yes > /dev/null 2>&1 || true
check "evened out, there is room for them again ($(($(left) >> 20)) MB)" '[ "$(left)" -ge 1000000000 ]'
echo "A year went by."
