#!/usr/bin/env bash
# Rehearses the installer's disk work on two scratch loop devices with a small
# stand-in system. Needs root. The package manager, image builder and boot
# loader are replaced by a stub; everything else is real.
# The checks are small shell expressions kept in single quotes and run later.
# shellcheck disable=SC2016,SC2034,SC2002,SC2012,SC2013,SC2015,SC2046,SC2086,SC2317,SC2329
set -euo pipefail
# shellcheck source=tests/whole-grep.sh
. "$(dirname "$0")/whole-grep.sh"
BIN="$(readlink -f "${1:-$(dirname "$0")/../target/debug/discovery-installer}")"
T="$(mktemp -d /tmp/discovery-install-test.XXXXXX)"
pass=0
ok() { pass=$((pass + 1)); printf '  ok   %s\n' "$1"; }
fail() { printf '  FAIL %s\n' "$1"; [ -f /var/log/discovery-install.log ] && tail -15 /var/log/discovery-install.log; exit 1; }
check() { if eval "$2"; then ok "$1"; else fail "$1   [$2]"; fi; }
cleanup() {
  umount "$T/source-img" 2>/dev/null || true
  for m in $(grep "$T/repair" /proc/mounts | awk '{print $2}' | sort -r); do umount "$m" 2>/dev/null || true; done
  umount -R "$T/look" 2>/dev/null || true; umount -R "$T/work/target" 2>/dev/null || true; umount "$T/work/top" 2>/dev/null || true
  [ -z "${ESP:-}" ] || losetup -d "$ESP" 2>/dev/null || true
  [ -z "${BACKUP:-}" ] || losetup -d "$BACKUP" 2>/dev/null || true
  [ -z "${ROOT:-}" ] || losetup -d "$ROOT" 2>/dev/null || true
  [ ! -f /dev/mapper/discovery-backup ] || rm -f /dev/mapper/discovery-backup
  rm -rf "$T"
}
trap cleanup EXIT

truncate -s 300M "$T/esp.img"; truncate -s 8G "$T/root.img"
# Some test machines have no FAT support in the kernel; use ext4 there.
ESPFS=""; grep -qw vfat /proc/filesystems || ESPFS=ext4
ESP=$(losetup --find --show "$T/esp.img"); ROOT=$(losetup --find --show "$T/root.img")

# A stand-in for the system image on the USB stick.
S="$T/source"
mkdir -p "$S"/{etc/discovery,etc/greetd,etc/mkinitcpio.conf.d,etc/skel/.config,home,root,var/lib/pacman/local/fake-1.0-1,boot,efi} \
  "$S"/usr/{bin,lib/systemd/system,lib/modules/6.12.1-arch1-1,share/discovery/target/etc/mkinitcpio.d,share/plymouth/themes/discovery,share/plymouth/themes/discovery-orbit,share/plymouth/themes/other,share/systemd,share/kbd/keymaps/i386/colemak,local}
touch "$S/usr/share/plymouth/themes/discovery/discovery.plymouth" "$S/usr/share/plymouth/themes/discovery-orbit/discovery-orbit.plymouth"
echo "2026/11/30" > "$S/etc/discovery/pin"
echo "live" > "$S/etc/hostname"
printf '[terminal]\nvt = "1"\n\n[default_session]\ncommand = "cosmic-greeter-start"\nuser = "cosmic-greeter"\n' > "$S/etc/greetd/cosmic-greeter.toml"
echo "HOOKS=(archiso)" > "$S/etc/mkinitcpio.conf.d/archiso.conf"
mkdir -p "$S/etc/pam.d"; cp iso/airootfs/etc/pam.d/discovery-sign-in-once "$S/etc/pam.d/"; echo "auth include system-local-login" > "$S/etc/pam.d/greetd"
touch "$S/etc/skel/.config/cosmic-initial-setup-done"
printf 'root::0:0::/root:/bin/bash\n' > "$S/etc/passwd"; printf 'root::19000::::::\n' > "$S/etc/shadow"; printf 'root:x:0:\nwheel:x:998:\n' > "$S/etc/group"
echo "desc" > "$S/var/lib/pacman/local/fake-1.0-1/desc"
head -c 3000000 /dev/urandom > "$S/usr/lib/modules/6.12.1-arch1-1/vmlinuz"; echo linux > "$S/usr/lib/modules/6.12.1-arch1-1/pkgbase"
touch "$S/usr/lib/systemd/systemd" "$S/usr/bin/bash"
printf '[Unit]\nDescription=Graphical\n' > "$S/usr/lib/systemd/system/graphical.target"
printf '[Unit]\nDescription=x\n[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=multi-user.target\n' > "$S/usr/lib/systemd/system/discovery-finalize.service"
printf 'discovery-finalize.service\nnot-there.service\n' > "$S/usr/share/discovery/enable-units.txt"
echo "PRESETS=('default')" > "$S/usr/share/discovery/target/etc/mkinitcpio.d/linux.preset"
printf 'us us pc105 - x\ncolemak us pc105 colemak x\n' > "$S/usr/share/systemd/kbd-model-map"
touch "$S/usr/share/kbd/keymaps/i386/colemak/colemak.map.gz"
head -c 20000000 /dev/urandom > "$S/usr/big.bin"

cat > "$T/fake-chroot" <<'FAKE'
#!/usr/bin/env bash
root="$1"; shift
[ -n "${DISCOVERY_INSTALLING:-}" ] || exit 9
case "$1" in
  locale-gen|hwclock|pacman-key) exit 0 ;;
  usermod) sed -i 's/^root:[^:]*:/root:!:/' "$root/etc/shadow" ;;
  useradd) u="${@: -1}"; echo "$u:x:1000:1000:$8:/home/$u:/bin/bash" >> "$root/etc/passwd"; echo "$u:!:19000::::::" >> "$root/etc/shadow"
           mkdir -p "$root/home/$u"; cp -a "$root/etc/skel/." "$root/home/$u/" ;;
  chpasswd) IFS=: read -r u p; [ -n "$p" ] || exit 3; sed -i "s|^$u:[^:]*:|$u:\$y\$fakehash$(printf %s "$p" | md5sum | cut -c1-12):|" "$root/etc/shadow" ;;
  chown) exit 0 ;;
  mkinitcpio) [ -f "$root/boot/vmlinuz-linux" ] || exit 4; [ -f "$root/usr/share/plymouth/themes/discovery/keyboard.png" ] || exit 5
              head -c 9000000 /dev/urandom > "$root/boot/discovery.efi" ;;
  bootctl) mkdir -p "$root/efi/EFI/systemd" "$root/efi/EFI/BOOT" "$root/efi/loader"; echo x > "$root/efi/EFI/systemd/systemd-bootx64.efi"; echo x > "$root/efi/EFI/BOOT/BOOTX64.EFI" ;;
  pacman) [ "$2" = -Qqe ] || exit 8; printf 'base\nlinux\ncosmic\n' ;;
  *) echo "fake-chroot: unexpected: $*" >&2; exit 8 ;;
esac
FAKE
chmod +x "$T/fake-chroot"

cfg() { cat <<JSON
{"disk":"","full_name":"Al: Sample, Jr","username":"al","hostname":"ALLT","password":"correct horse battery",
 "encrypt":false,"autologin":$1,"secure_boot":true,"pin_unlock":true,"timezone":"America/Denver","locale":"fr_FR.UTF-8",
 "kb_layout":"us","kb_variant":"colemak","kb_name":"English (Colemak)",
 "apps":["collabora","signal"],"parts":["games/steam","dev/zed"],
 "test":{"esp_dev":"$ESP","root_dev":"$ROOT","source":"${SRC:-$S}","work":"$T/work","esp_fs":"$ESPFS"}}
JSON
}

echo "1. A full install onto scratch devices"
# An app that "comes on the stick": one image file holding a program with its executable mark.
mkdir -p "$T/apps/app/app.zen_browser.zen/bin" "$S/usr/share/discovery" "$S/var/lib/flatpak"
printf '#!/bin/sh\n' > "$T/apps/app/app.zen_browser.zen/bin/zen"; chmod 755 "$T/apps/app/app.zen_browser.zen/bin/zen"
mksquashfs "$T/apps" "$S/usr/share/discovery/flatpak.sfs" -comp zstd -noappend -quiet -no-progress
# The Wi-Fi joined on the stick, and a work network, which stays behind.
mkdir -p "$T/work-networks"
printf '[connection]\nid=Home: up\nuuid=u-1\ntype=wifi\ninterface-name=wlan0\npermissions=user:live:;\n\n[wifi]\nmode=infrastructure\nssid=Home: up\n\n[wifi-security]\nkey-mgmt=wpa-psk\npsk=cedar-lamp-44\n' > "$T/work-networks/Home: up.nmconnection"
printf '[connection]\nid=Work\ntype=wifi\n\n[802-1x]\nidentity=al\n' > "$T/work-networks/Work.nmconnection"
cfg true | DISCOVERY_CHROOT="$T/fake-chroot" "$BIN" --backend > "$T/events" || { cat "$T/events" | tail -3; fail "the installer finished"; }
check "it reported completion" 'tail -1 "$T/events" | grep -q "\"t\":\"done\""'
check "progress went up without going backwards" 'python3 -c "
import json,sys
p=[json.loads(l)[\"percent\"] for l in open(\"$T/events\") if \"progress\" in l]
assert p==sorted(p) and p[0]<=2 and p[-1]==100 and len(p)>8, p"'
check "copy progress was reported while copying" 'grep -c "Copying DiscoveryOS" "$T/events" | awk "{exit !(\$1>=2)}"'
check "everything was unmounted afterwards" '! grep -q "$T/work" /proc/mounts'

mkdir -p "$T/look"; mount "$ROOT" "$T/look"
ID=$(ls "$T/look/@sys")
check "the drive has the expected layout" '[ "$(ls $T/look | sort | tr "\n" " ")" = "@home @home-history @root @sys @var " ] && [ -n "$ID" ]'
R="$T/look/@sys/$ID"
check "the system was copied" 'cmp -s "$S/usr/big.bin" "$R/usr/big.bin"'
check "shared folders live outside the version" '[ -d "$T/look/@home/al" ] && [ -z "$(ls -A $R/home)" ] && [ -z "$(ls -A $R/var)" ]'
check "startup settings name this version and no drive lock" 'grep -q "rootflags=subvol=@sys/$ID " "$R/etc/kernel/cmdline" && ! grep -q luks "$R/etc/kernel/cmdline"'
FSU=$(blkid -s UUID -o value "$ROOT"); ESU=$(blkid -s UUID -o value "$ESP")
check "fstab uses the real drive identifiers" 'grep -q "^UUID=$FSU  /home " "$R/etc/fstab" && grep -q "^UUID=$ESU  /efi " "$R/etc/fstab" && grep -q "root=UUID=$FSU " "$R/etc/kernel/cmdline"'
check "package date carried over from the stick" '[ "$(cat $R/etc/discovery/pin)" = "2026/11/30" ] && grep -q "repos/2026/11/30/" "$R/etc/pacman.d/mirrorlist"'
check "a new machine identity was made" '[ "$(wc -c < $R/etc/machine-id)" = 33 ]'
W="$R/etc/NetworkManager/system-connections"
check "the Wi-Fi of the installer is kept, for everyone and only readable by the system" '[ "$(ls "$W")" = "Home: up.nmconnection" ] && [ "$(stat -c "%a %u" "$W/Home: up.nmconnection")" = "600 0" ] && grep -qx "psk=cedar-lamp-44" "$W/Home: up.nmconnection" && ! grep -q "^permissions\|^interface-name" "$W/Home: up.nmconnection"'
check "name, language, time zone" '[ "$(cat $R/etc/hostname)" = ALLT ] && grep -q "^LANG=fr_FR.UTF-8" "$R/etc/locale.conf" && grep -q "^fr_FR.UTF-8 UTF-8" "$R/etc/locale.gen" && grep -q "^en_US.UTF-8 UTF-8" "$R/etc/locale.gen" && [ "$(readlink $R/etc/localtime)" = /usr/share/zoneinfo/America/Denver ]'
check "keyboard for console, unlock screen and desktop" 'grep -q "^KEYMAP=colemak" "$R/etc/vconsole.conf" && grep -q "^XKBVARIANT=colemak" "$R/etc/vconsole.conf" && grep -q "variant: \"colemak\"" "$R/usr/local/share/cosmic/com.system76.CosmicComp/v1/xkb_config" && grep -q colemak "$T/look/@home/al/.config/cosmic/com.system76.CosmicComp/v1/xkb_config"'
check "the keyboard label was drawn for every unlock screen design, and only those" 'file "$R/usr/share/plymouth/themes/discovery/keyboard.png" | grep -q "PNG image" && file "$R/usr/share/plymouth/themes/discovery-orbit/keyboard.png" | grep -q "PNG image" && [ ! -e "$R/usr/share/plymouth/themes/other/keyboard.png" ]'
check "live-only settings removed, installed-only settings added" '[ ! -e "$R/etc/mkinitcpio.conf.d/archiso.conf" ] && [ -f "$R/etc/mkinitcpio.d/linux.preset" ]'
check "package database moved into the version" '[ -f "$R/usr/lib/discovery/pacman/local/fake-1.0-1/desc" ] && [ "$(readlink $T/look/@var/lib/pacman)" = /usr/lib/discovery/pacman ] && grep -q "^DBPath = /usr/lib/discovery/pacman/" "$R/etc/pacman.d/discovery-options.conf"'
check "the bundled app is unpacked and can still be run" '[ -x "$T/look/@var/lib/flatpak/app/app.zen_browser.zen/bin/zen" ]'
check "the image file itself is not copied to the drive" '[ ! -e "$R/usr/share/discovery/flatpak.sfs" ]'
check "the system as installed is pinned as the Original" 'python3 -c "import json,sys;p=json.load(open(sys.argv[1]))[\"pins\"];sys.exit(0 if len(p)==1 and p[0][\"kind\"]==\"original\" else 1)" "$T/look/@var/lib/discovery/state.json"'
check "the starting package list is recorded" 'grep -qx cosmic "$T/look/@var/lib/discovery/base-packages"'
check "Secure Boot is left to finish after the first start, and no PIN reminder without a locked drive" '[ -e "$T/look/@var/lib/discovery/wish-secureboot" ] && [ ! -e "$T/look/@var/lib/discovery/wish-pin" ]'
check "account created, name cleaned, root locked" 'grep -q "^al:x:1000:1000:Al Sample Jr:" "$R/etc/passwd" && grep -q "^root:!:" "$R/etc/shadow" && grep -q "^al:\$y\$fakehash" "$R/etc/shadow"'
check "the password is nowhere in the log or records" '! grep -rq "correct horse" /var/log/discovery-install.log "$T/look/@var" "$T/events"'
check "bulky folders are kept out of file history" 'btrfs subvolume list "$T/look" | grep -q "@home/al/.cache" && btrfs subvolume list "$T/look" | grep -q "Steam"'
check "skips the second sign-in when asked" 'grep -A2 "^\[initial_session\]" "$R/etc/greetd/cosmic-greeter.toml" | grep -q "user = \"al\""'
check "and signs in with Discovery's rules (greetd 0.10.3 uses [general])" 'grep -A3 "^\[general\]" "$R/etc/greetd/cosmic-greeter.toml" | grep -q "service = \"discovery-sign-in-once\""'
check "services switched on, unknown ones only logged" '[ -L "$R/etc/systemd/system/multi-user.target.wants/discovery-finalize.service" ] && [ "$(readlink $R/etc/systemd/system/default.target)" = /usr/lib/systemd/system/graphical.target ] && grep -q "could not enable not-there.service" /var/log/discovery-install.log'
check "kernel copied for the image builder" 'cmp -s "$S/usr/lib/modules/6.12.1-arch1-1/vmlinuz" "$R/boot/vmlinuz-linux"'
check "records for updates and first-start downloads" 'python3 -c "
import json
s=json.load(open(\"$T/look/@var/lib/discovery/state.json\")); assert s[\"versions\"][0][\"id\"]==\"$ID\" and s[\"versions\"][0][\"pin\"]==\"2026/11/30\"
q=json.load(open(\"$T/look/@var/lib/discovery/setup-queue.json\")); ids=[j[\"id\"] for j in q[\"jobs\"]]
assert ids==[\"always/zen\",\"always/calculator\",\"app/collabora\",\"app/signal\",\"games/steam\",\"dev/zed\"] and q[\"user\"]==\"al\", ids"'
check "install log kept on the new system" '[ -s "$T/look/@var/log/discovery/install.log" ]'
umount "$T/look"
mount "$ESP" "$T/look"
check "boot partition: loader, settings and this version's image" '[ -f "$T/look/EFI/systemd/systemd-bootx64.efi" ] && [ -f "$T/look/EFI/BOOT/BOOTX64.EFI" ] && grep -q "^editor no" "$T/look/loader/loader.conf" && [ "$(stat -c %s $T/look/EFI/Linux/discovery-$ID.efi)" = 9000000 ]'
umount "$T/look"

echo "2. Installing again over the top works (the drive is wiped first), from a system image as on the USB stick"
sleep 1.1   # version names are timestamps to the second; make sure this one differs
# The USB session's system is a squashfs image mounted read-only (archiso): it
# is unpacked with unsquashfs on every processor core instead of copied by rsync (5.119).
mkdir -p "$T/source-img" "$S/efi/EFI"; echo stick > "$S/efi/EFI/stick-only"
ln "$S/usr/bin/bash" "$S/usr/bin/sh-hard"; ln -s bash "$S/usr/bin/sh"; chmod 4755 "$S/usr/bin/bash"
touch -d "2020-02-03 04:05:06" "$S/usr/big.bin"
if command -v setfattr >/dev/null; then setfattr -n security.capability -v 0x0100000200200000000000000000000000000000 "$S/usr/bin/bash"; fi
mksquashfs "$S" "$T/source.sfs" -comp xz -b 1M -noappend -quiet -no-progress
rm -rf "$S/efi/EFI" "$S/usr/bin/sh-hard" "$S/usr/bin/sh"
mount -o loop,ro "$T/source.sfs" "$T/source-img"
SRC="$T/source-img" cfg false | DISCOVERY_CHROOT="$T/fake-chroot" "$BIN" --backend > "$T/events2" || { tail -3 "$T/events2"; fail "second install finished"; }
umount "$T/source-img"
mount "$ROOT" "$T/look"
R2="$T/look/@sys/$(ls $T/look/@sys)"
check "only the new version is there" '[ "$(ls $T/look/@sys | wc -l)" = 1 ] && [ "$(ls $T/look/@sys)" != "$ID" ]'
check "no automatic sign-in unless asked" '! grep -q initial_session "$R2/etc/greetd/cosmic-greeter.toml"'
check "the image was unpacked, not copied file by file" 'grep -q "the system was unpacked in" /var/log/discovery-install.log && ! grep -qF "run: rsync $T/source-img/ ->" /var/log/discovery-install.log'
check "copy progress was reported while unpacking" 'grep -c "Copying DiscoveryOS" "$T/events2" | awk "{exit !(\$1>=2)}"'
check "files, times, modes and links arrive as they are in the image" 'cmp -s "$S/usr/big.bin" "$R2/usr/big.bin" && [ "$(stat -c %Y "$R2/usr/big.bin")" = "$(stat -c %Y "$S/usr/big.bin")" ] && [ "$(stat -c %a "$R2/usr/bin/bash")" = 4755 ] && [ "$(stat -c %i "$R2/usr/bin/bash")" = "$(stat -c %i "$R2/usr/bin/sh-hard")" ] && [ "$(readlink "$R2/usr/bin/sh")" = bash ]'
if command -v getfattr >/dev/null; then
  check "and so do extended attributes (file capabilities)" 'getfattr -n security.capability "$R2/usr/bin/bash" >/dev/null 2>&1'
fi
check "the stick's startup files and the bundled apps image stay behind" '[ ! -e "$R2/efi/EFI/stick-only" ] && [ ! -e "$R2/usr/share/discovery/flatpak.sfs" ]'
check "the bundled app is still unpacked from inside the image" '[ -x "$T/look/@var/lib/flatpak/app/app.zen_browser.zen/bin/zen" ]'
umount "$T/look"
mount "$ESP" "$T/look"
check "and the startup partition holds only what the installer put there" '[ ! -e "$T/look/EFI/stick-only" ] && [ -f "$T/look/EFI/systemd/systemd-bootx64.efi" ]'
umount "$T/look"

echo "2b. Repair mode can open that installation"
rp() { DISCOVERY_REPAIR_DEV="$ROOT" DISCOVERY_REPAIR_ESP="$ESP" DISCOVERY_REPAIR_DIR="$T/repair" DISCOVERY_NO_EFI=1 DISCOVERY_CHROOT="$T/fake-chroot" DISCOVERY_INSTALLING=1 "$BIN" --repair "$@"; }
check "it is found" 'rp find | grep -q "\"dev\":\"$ROOT\""'
OPENED=$(rp open "$ROOT" < /dev/null)
NOW=$(echo "$OPENED" | python3 -c "import json,sys;b=json.load(sys.stdin)[\"ok\"][\"builds\"];print(b[0][\"id\"] if len(b)==1 and b[0][\"current\"] and b[0][\"kept\"]==\"Original\" else \"\")")
check "its one build is listed as the Original and the one that starts" '[ -n "$NOW" ]'
check "the files are there to copy, and cannot be changed" '[ -d "$T/repair/home/al" ] && ! touch "$T/repair/home/al/x" 2>/dev/null'
check "the whole system is mounted for a terminal" '[ -f "$T/repair/target/etc/hostname" ] && [ -d "$T/repair/target/efi/EFI" ]'
rm -f "$T/repair/esp/EFI/systemd/systemd-bootx64.efi" "$T/repair/esp/EFI/Linux/discovery-$NOW.efi"
FIXED=$(rp fix-boot)
check "fixing the startup menu puts the loader and the startup image back" 'echo "$FIXED" | grep -q "\"ok\"" && [ -f "$T/repair/esp/EFI/systemd/systemd-bootx64.efi" ] && [ -f "$T/repair/esp/EFI/Linux/discovery-$NOW.efi" ]'
check "and lists the builds to start again" 'rp builds | grep -q "\"id\":\"$NOW\""'
truncate -s 1000000 "$T/repair/esp/EFI/Linux/discovery-$NOW.efi"
rp fix-boot >/dev/null
check "a startup image that was cut short is put back whole" 'cmp -s "$T/repair/target/boot/discovery.efi" "$T/repair/esp/EFI/Linux/discovery-$NOW.efi"'
check "picking a build records the choice" 'rp start "$NOW" | grep -q "\"current\":true" && grep -q "\"chosen\": *\"$NOW\"" "$T/repair/top/@var/lib/discovery/state.json"'
check "a build that is not there is refused" '{ rp start 20200101.000000 || true; } | grep -q "\"error\""'
rp close >/dev/null
check "closing leaves nothing mounted" '! grep -q "$T/repair" /proc/mounts'
if command -v btrfs >/dev/null; then
  HURT="$(dirname "$0")/damage-btrfs.py"
  cp "$(losetup -nO BACK-FILE "$ROOT")" "$T/before-damage.img"
  # Something written for certain just before the power goes: the drive as it is at that moment.
  mount -o noatime,subvol=@home "$ROOT" "$T/look"; for n in $(seq 40); do echo "$n" > "$T/look/last"; sync "$T/look/last"; done
  cp "$(losetup -nO BACK-FILE "$ROOT")" "$T/cut.img"; umount "$T/look"
  hurt() { # IMAGE WHAT: as the drive, damaged
    cp "$1" "$(losetup -nO BACK-FILE "$ROOT")"; blockdev --flushbufs "$ROOT"
    python3 "$HURT" "$2" "$ROOT" >/dev/null
    ! mount -o noatime "$ROOT" "$T/look" 2>/dev/null || { umount "$T/look"; return 1; }
  }
  check "a power cut's damage to the last writes keeps the drive from opening" 'hurt "$T/cut.img" log'
  MENDED=$(rp open "$ROOT" < /dev/null || true)
  check "Repair puts it right, says so, and lists the build" 'echo "$MENDED" | grep -q "put right" && echo "$MENDED" | grep -q "$NOW" && [ -d "$T/repair/home/al" ]'
  rp close >/dev/null
  check "and it opens as usual from then on" 'mount -o noatime "$ROOT" "$T/look" && umount "$T/look"'
  check "a damaged front page keeps it from opening" 'hurt "$T/before-damage.img" super'
  MENDED=$(rp open "$ROOT" < /dev/null || true)
  check "Repair puts that right too" 'echo "$MENDED" | grep -q "put right" && echo "$MENDED" | grep -q "$NOW"'
  rp close >/dev/null
  check "so does a damaged table of contents" 'hurt "$T/before-damage.img" root'
  MENDED=$(rp open "$ROOT" < /dev/null || true)
  check "then the files can still be had, to read" 'echo "$MENDED" | grep -q "\"target\":\"\"" && [ -d "$T/repair/home/al" ] && ! touch "$T/repair/home/al/x" 2>/dev/null'
  check "and nothing else is tried on it" 'rp fix-boot | grep -q "too damaged" || { rp fix-boot || true; } | grep -q "too damaged"'
  rp close >/dev/null
  check "closing leaves nothing mounted again" '! grep -q "$T/repair" /proc/mounts'
  cp "$T/before-damage.img" "$(losetup -nO BACK-FILE "$ROOT")"; blockdev --flushbufs "$ROOT"
  rm -f "$T/before-damage.img" "$T/cut.img"
fi

echo "3. Problems are reported, and nothing stays mounted"
bad() { { cfg false | sed "$1" | DISCOVERY_CHROOT="$T/fake-chroot" "$BIN" --backend 2>/dev/null || true; } | tail -1; }
check "bad sign-in name is refused before touching the drive" 'bad "s/\"username\":\"al\"/\"username\":\"Root User\"/" | grep -q "sign-in name"'
check "unknown time zone is refused" 'bad "s#America/Denver#Mars/Olympus#" | grep -q "time zone"'
cat > "$T/fake-fail" <<FAKE
#!/usr/bin/env bash
[ "\$2" = mkinitcpio ] && { echo "==> ERROR: something broke" >&2; exit 1; }
exec "$T/fake-chroot" "\$@"
FAKE
chmod +x "$T/fake-fail"
out=$({ cfg false | DISCOVERY_CHROOT="$T/fake-fail" "$BIN" --backend || true; } | tail -1)
check "a failing step gives a clear message" 'echo "$out" | grep -q "\"t\":\"error\"" && echo "$out" | grep -q "startup image"'
check "and leaves nothing mounted" '! grep -q "$T/work" /proc/mounts'

echo "3b. An image that will not unpack is copied file by file instead"
mkdir -p "$T/shim"
cat > "$T/shim/unsquashfs" <<'SHIM'
#!/usr/bin/env bash
# Half an unpack: some output, a cut-off file, then a failure.
d=""; while [ $# -gt 0 ]; do [ "$1" = -d ] && d="$2"; shift; done
printf '0\n7\n'; mkdir -p "$d/usr"; head -c 1000 /dev/zero > "$d/usr/big.bin"
echo "FATAL ERROR: read_block: failed to read block" >&2; exit 1
SHIM
chmod +x "$T/shim/unsquashfs"
sleep 1.1
mount -o loop,ro "$T/source.sfs" "$T/source-img"
SRC="$T/source-img" cfg false | PATH="$T/shim:$PATH" DISCOVERY_CHROOT="$T/fake-chroot" "$BIN" --backend > "$T/events3" || { tail -3 "$T/events3"; fail "the install with a failing unpack finished"; }
umount "$T/source-img"
check "it finished, by copying" 'tail -1 "$T/events3" | grep -q "\"t\":\"done\"" && grep -q "copying it file by file instead" /var/log/discovery-install.log && grep -qF "run: rsync $T/source-img/ ->" /var/log/discovery-install.log'
mount "$ROOT" "$T/look"
check "and the file the unpack cut short is whole" 'cmp -s "$S/usr/big.bin" "$T/look/@sys/$(ls $T/look/@sys)/usr/big.bin"'
umount "$T/look"

echo "4. Next to Windows, start to finish, with the choices from the extras step"
if command -v mkntfs >/dev/null && command -v sfdisk >/dev/null; then
  D="$T/disk.img"; truncate -s 40G "$D"
  sgdisk -a 2048 -n 1:1M:+100M -t 1:ef00 -n 2:0:+16M -t 2:0c01 -n 3:0:+39G -t 3:0700 -c 3:"Basic data partition" "$D" >/dev/null
  L=$(losetup --find --show -o $((117<<20)) --sizelimit $((39<<30)) "$D"); mkntfs -Q -q -L Windows "$L" >/dev/null 2>&1; losetup -d "$L"
  WSTART=$((117<<20)); FREE=$(( (117+10*1024)<<20 ))
  cat > "$T/win.json" <<JSON
{"disk":"$D","full_name":"Sam","username":"sam","hostname":"pc","password":"correct horse battery","encrypt":false,"autologin":false,
 "timezone":"UTC","locale":"en_US.UTF-8","kb_layout":"us","kb_variant":"","kb_name":"English (US)","apps":[],"parts":["ai/local","ai/voice"],
 "swap":"file","clock12":true,"wishes":["nvidia","firmware"],
 "ai":{"folders":["Documents","Projects"],"edit":true,"never":["Documents/Private"],"models":"/mnt/big/models","voice":true,"files":false},
 "plan":{"mode":"alongside","shrink":{"part":{"number":3,"start":$WSTART,"size":$((39<<30))},"new_size":$((10<<30))},
         "create":[{"start":$FREE,"size":$((1<<30)),"role":"esp"},{"start":$((FREE+(1<<30))),"size":$((28<<30)),"role":"root"}]},
 "test":{"esp_dev":"","root_dev":"","source":"$S","work":"$T/work2","esp_fs":"$ESPFS","image":true}}
JSON
  DISCOVERY_CHROOT="$T/fake-chroot" "$BIN" --backend < "$T/win.json" > "$T/events4" || { tail -3 "$T/events4"; fail "the installer finished next to Windows"; }
  check "it reported completion" 'tail -1 "$T/events4" | grep -q "\"t\":\"done\""'
  check "nothing is left mounted or attached" '! grep -q "$T/work2" /proc/mounts && [ -z "$(losetup -j "$D")" ]'
  check "Windows was made smaller and is still there" 'sfdisk --json "$D" | python3 -c "import json,sys;p=json.load(sys.stdin)[\"partitiontable\"][\"partitions\"];sys.exit(0 if len(p)==5 and p[2][\"size\"]==10*2097152 else 1)"'
  LR=$(losetup --find --show -o $((FREE+(1<<30))) --sizelimit $((28<<30)) "$D")
  mount "$LR" "$T/look"
  ID4=$(ls "$T/look/@sys"); R="$T/look/@sys/$ID4"
  check "a swap file was made in its own place, and compressed memory switched off" '[ -f "$T/look/@swap/swapfile" ] && grep -q "^/swap/swapfile  none  swap" "$R/etc/fstab" && grep -q "subvol=@swap" "$R/etc/fstab" && ! grep -q "^\[zram" "$R/etc/systemd/zram-generator.conf"'
  check "the startup settings name the new partition" 'grep -q "root=UUID=$(blkid -s UUID -o value "$LR") " "$R/etc/kernel/cmdline"'
  check "the clock choice is set for this account and new ones" '[ "$(cat "$T/look/@home/sam/.config/cosmic/com.system76.CosmicAppletTime/v1/military_time")" = false ] && [ "$(cat "$R/etc/skel/.config/cosmic/com.system76.CosmicAppletTime/v1/military_time")" = false ]'
  check "the apps get a way to restart into Windows" 'grep -q "discovery windows" "$R/usr/local/share/applications/org.discoveryos.RestartWindows.desktop"'
  check "hardware choices and Local AI are queued for first start, the driver first" 'python3 -c "
import json
q=json.load(open(\"$T/look/@var/lib/discovery/setup-queue.json\")); ids=[j[\"id\"] for j in q[\"jobs\"]]
assert ids==[\"hw/nvidia\",\"always/zen\",\"always/calculator\",\"ai/local\",\"ai/voice\",\"hw/firmware\"], ids
assert q[\"jobs\"][0][\"pacman\"]==[\"nvidia-open\",\"nvidia-utils\"] and q[\"jobs\"][3][\"run\"][0]==\"ai-engine\"
a=json.load(open(\"$T/look/@var/lib/discovery/ai.json\"))
assert a[\"folders\"]==[\"Documents\",\"Projects\"] and a[\"edit\"] and a[\"models\"]==\"/mnt/big/models\" and a[\"files\"] is False, a"'
  umount "$T/look"; losetup -d "$LR"
  LE=$(losetup --find --show -o $FREE --sizelimit $((1<<30)) "$D"); mount "$LE" "$T/look"
  check "its own startup partition holds the loader, with no menu delay" '[ -f "$T/look/EFI/Linux/discovery-$ID4.efi" ] && grep -q "^timeout 0" "$T/look/loader/loader.conf"'
  umount "$T/look"; losetup -d "$LE"
else
  echo "  skipped: the tools for Windows partitions are not installed here"
fi

echo "5. With files from a backup (tests/bring-back.sh spoils backups; this is the way through the installer)"
chmod 711 "$T"   # the new account has to reach its home folder
truncate -s 3G "$T/backup.img"; mkfs.ext4 -q -L "Blue drive" "$T/backup.img"; BACKUP=$(losetup --find --show "$T/backup.img")
mount "$BACKUP" "$T/look"; A="$T/look/Discovery backup/study"; O="$A/2026-12-07_2145/al"
mkdir -p "$O/Documents" "$O/.config/app" "$O/.config/cosmic/com.system76.CosmicAppletTime/v1"
echo dear > "$O/Documents/letter.txt"; echo 1 > "$O/.config/app/set"; echo old > "$O/.config/cosmic/com.system76.CosmicAppletTime/v1/military_time"
chown -R 1234:1234 "$O"
echo '{"version":1,"id":"0123456789abcdef0123456789abcdef","made":1,"people":{}}' > "$A/about-this-computer.json"
before=$(cd "$T/look" && find . -printf '%p %m %U %s %T@\n' | sort | md5sum); umount "$T/look"
BU=$(blkid -p -s UUID -o value "$BACKUP")
# This one gives the home folder to the new account, as the real program does.
cat > "$T/chroot-own" <<OWN
#!/usr/bin/env bash
[ "\$2" = chown ] && { chown -R 1000:1000 "\$1\${@: -1}"; exit; }
exec "$T/fake-chroot" "\$@"
OWN
chmod +x "$T/chroot-own"
withback() { cfg false | sed "s/^ \"apps\"/ \"restore\":{\"uuid\":\"$BU\",\"drive\":\"Blue drive\",\"computer\":\"study\",\"snapshot\":\"2026-12-07_2145\",\"person\":\"al\",\"other_apps\":[[\"org.kde.krita\",\"Krita\"]],\"packages\":[\"htop\"]},\n \"apps\"/"; }
sleep 1.1
withback | sed "s#\"disk\":\"\"#\"disk\":\"$BACKUP\"#" | DISCOVERY_CHROOT="$T/chroot-own" "$BIN" --backend > "$T/events5" 2>/dev/null || true
check "the drive with the backup is refused as the one to install on" 'tail -1 "$T/events5" | grep -q "holds the backup" && [ "$(wc -l < "$T/events5")" = 1 ]'
# Another locked drive was opened to look inside, and then this backup was
# picked: its lock is closed before any drive is touched (it may be the one to
# install on). The lock and the tool are stand-ins.
LOCK=/dev/mapper/discovery-backup; mkdir -p "$T/locktool"
if [ ! -e "$LOCK" ]; then
  mkdir -p /dev/mapper; touch "$LOCK"
  printf '#!/bin/sh\n[ "$1 $2" = "close discovery-backup" ] && { wc -l < "%s"; rm -f %s; } >> "%s"\nexit 0\n' "$T/events5" "$LOCK" "$T/closed" > "$T/locktool/cryptsetup"
  chmod +x "$T/locktool/cryptsetup"
else echo 0 > "$T/closed"; fi
withback | PATH="$T/locktool:$PATH" DISCOVERY_CHROOT="$T/chroot-own" "$BIN" --backend > "$T/events5" || { tail -3 "$T/events5"; fail "the install with a backup finished"; }
check "a lock opened on another drive is closed before the drives are touched" '[ "$(cat "$T/closed")" = 0 ]'
check "it finished, and says the files are back" 'tail -1 "$T/events5" | grep -q "\"t\":\"done\"" && grep "\"t\":\"files\"" "$T/events5" | grep -q "\"back\":\"all\",\"left\":\"\""'
check "progress still only goes up" 'python3 -c "
import json
p=[json.loads(l)[\"percent\"] for l in open(\"$T/events5\") if \"\\\"progress\\\"\" in l]
assert p==sorted(p) and p[-1]==100, p"'
check "nothing stays mounted" '! grep -qE "$T/work|run/discovery/bring-back" /proc/mounts'
mount "$ROOT" "$T/look"; H="$T/look/@home/al"; V="$T/look/@var/lib/discovery"
check "the files are there and belong to the account" '[ "$(cat "$H/Documents/letter.txt")" = dear ] && [ "$(cat "$H/.config/app/set")" = 1 ] && [ -z "$(find "$H" ! -uid 1000)" ]'
check "what was chosen in the installer wins" '[ "$(cat "$H/.config/cosmic/com.system76.CosmicAppletTime/v1/military_time")" = true ]'
check "nothing waits any more, and where it came from is remembered" '[ ! -e "$V/bring-back.json" ] && grep -q study "$V/brought-back.json"'
check "the other apps are queued" 'python3 -c "
import json
ids=[j[\"id\"] for j in json.load(open(\"$V/setup-queue.json\"))[\"jobs\"]]; assert ids[-2:]==[\"back/org.kde.krita\",\"back/packages\"], ids"'
umount "$T/look"; mount -o ro "$BACKUP" "$T/look"
check "the backup did not change" '[ "$(cd "$T/look" && find . -printf "%p %m %U %s %T@\n" | sort | md5sum)" = "$before" ]'
umount "$T/look"
losetup -d "$BACKUP"; BACKUP=""; sleep 1.1
withback | DISCOVERY_CHROOT="$T/chroot-own" "$BIN" --backend > "$T/events6" || { tail -3 "$T/events6"; fail "the install without the backup drive finished"; }
mount "$ROOT" "$T/look"
check "with the drive pulled out it still installs, and the files wait for it" 'grep -q "\"back\":\"unplugged\"" "$T/events6" && tail -1 "$T/events6" | grep -q "\"t\":\"done\"" && grep -q study "$V/bring-back.json"'
umount "$T/look"

echo
echo "All $pass checks passed."
