#!/usr/bin/env bash
# Exercises updates, settings carry-over, going back, clean-up and file
# history on a real (scratch) Btrfs filesystem. Needs root. Touches nothing
# outside its own temporary folder.
# The checks are small shell expressions kept in single quotes and run later.
# shellcheck disable=SC2016,SC2034,SC2002,SC2012,SC2015,SC2046,SC2086,SC2317,SC2329
set -euo pipefail
# shellcheck source=tests/whole-grep.sh
. "$(dirname "$0")/whole-grep.sh"

BIN="${1:-$(dirname "$0")/../target/debug/discovery}"
BIN="$(readlink -f "$BIN")"
T="$(mktemp -d /tmp/discovery-test.XXXXXX)"
pass=0
ok()   { pass=$((pass + 1)); printf '  ok   %s\n' "$1"; }
fail() { printf '  FAIL %s\n' "$1"; exit 1; }
check() { if eval "$2"; then ok "$1"; else fail "$1   [$2]"; fi; }
cleanup() { [ -n "${KEEP:-}" ] && { echo "kept $T"; return; }; umount "$T/small" 2>/dev/null || true; umount "$T/top" 2>/dev/null || true; rm -rf "$T"; }
trap cleanup EXIT

truncate -s 12G "$T/disk.img"
mkfs.btrfs -q -f "$T/disk.img"
mkdir -p "$T/top" "$T/esp/EFI/Linux" "$T/state" "$T/log" "$T/run" "$T/archive"
mount -o loop "$T/disk.img" "$T/top"

V1=20261101.090000
btrfs subvolume create "$T/top/@sys" >/dev/null
btrfs subvolume create "$T/top/@sys/$V1" >/dev/null
btrfs subvolume create "$T/top/@home" >/dev/null
btrfs subvolume create "$T/top/@home-history" >/dev/null
R="$T/top/@sys/$V1"
mkdir -p "$R"/etc/{discovery,kernel,pacman.d,NetworkManager/system-connections} "$R"/usr/lib/{systemd,modules/6.12.1-arch1-1} "$R"/usr/bin "$R"/boot
echo "$V1" > "$R/etc/discovery/version"
echo "2026/10/29" > "$R/etc/discovery/pin"
echo "rd.luks.name=abc=discovery root=UUID=fff rootflags=subvol=@sys/$V1 rw quiet splash" > "$R/etc/kernel/cmdline"
echo "Server = old" > "$R/etc/pacman.d/mirrorlist"
echo "# fstab" > "$R/etc/fstab"
echo "allt" > "$R/etc/hostname"
printf 'root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\n' > "$R/etc/passwd"
printf 'root:!:19000::::::\nal:OLDHASH:19000:0:99999:7:::\n' > "$R/etc/shadow"; chmod 600 "$R/etc/shadow"
echo "[options]" > "$R/etc/pacman.conf"
touch "$R/usr/lib/systemd/systemd" "$R/usr/bin/bash" "$R/usr/lib/modules/6.12.1-arch1-1/vmlinuz"
head -c 9000000 /dev/urandom > "$R/boot/discovery.efi"
cp "$R/boot/discovery.efi" "$T/esp/EFI/Linux/discovery-$V1.efi"

# The package archive, as a folder: one entry per day that "exists".
mkday() { mkdir -p "$T/archive/$1/core/os/x86_64"; touch "$T/archive/$1/core/os/x86_64/core.db"; }
TODAY=$(date -u +%s)
for back in 3 4 5; do mkday "$(date -u -d "@$((TODAY - back * 86400))" +%Y/%m/%d)"; done
PIN_NEW="$(date -u -d "@$((TODAY - 3 * 86400))" +%Y/%m/%d)"

# Stands in for arch-chroot + pacman + mkinitcpio.
cat > "$T/fake-chroot" <<'FAKE'
#!/usr/bin/env bash
root="$1"; shift
[ -n "${DISCOVERY_STAGING:-}" ] || { echo "fake-chroot: DISCOVERY_STAGING not set" >&2; exit 9; }
case "$*" in
  "pacman -Sy --noconfirm --needed archlinux-keyring") echo refreshed >> "$root/usr/lib/list-source"; exit 0 ;;
  "pacman -S --noconfirm --needed archlinux-keyring") echo given >> "$root/usr/lib/list-source"; exit 0 ;;
  "pacman -Su --noconfirm"|"pacman -Su")
    # A download cut short: thrown away the first time, fetched again the second.
    if [ -n "${FAKE_DAMAGED:-}" ] && [ -e "$FAKE_DAMAGED" ]; then rm "$FAKE_DAMAGED"; echo "error: failed to commit transaction (invalid or corrupted package)" >&2; exit 1; fi
    [ -z "${FAKE_FAIL:-}" ] || { echo "error: failed to commit transaction" >&2; exit 1; }
    n=$(cat "$root/usr/lib/release" 2>/dev/null || echo 0); echo $((n + 1)) > "$root/usr/lib/release"
    grep -q '^newsvc:' "$root/etc/passwd" || echo "newsvc:x:970:970::/:/usr/bin/nologin" >> "$root/etc/passwd"
    grep -q '^newsvc:' "$root/etc/shadow" || echo "newsvc:!*:19500::::::" >> "$root/etc/shadow"
    echo "Color" >> "$root/etc/pacman.conf"
    echo "from the update" > "$root/etc/hostname.example"
    [ -n "${FAKE_NO_UKI:-}" ] || head -c 9500000 /dev/urandom > "$root/boot/discovery.efi"
    exit 0 ;;
  "pacman -Rnsu --noconfirm htop") rm -f "$root/usr/bin/htop" "$root/etc/htoprc"; head -c 9550000 /dev/urandom > "$root/boot/discovery.efi"; exit 0 ;;
  "mkinitcpio -P") head -c 9600000 /dev/urandom > "$root/boot/discovery.efi"; exit 0 ;;
  *) echo "fake-chroot: unexpected command: $*" >&2; exit 8 ;;
esac
FAKE
chmod +x "$T/fake-chroot"

export DISCOVERY_TOP="$T/top" DISCOVERY_ESP="$T/esp" DISCOVERY_STATE="$T/state" DISCOVERY_LOGDIR="$T/log" DISCOVERY_RUN="$T/run"
export DISCOVERY_NO_MOUNT=1 DISCOVERY_NO_EFI=1 DISCOVERY_CHROOT="$T/fake-chroot" DISCOVERY_ARCHIVE="file://$T/archive"
export DISCOVERY_BOOTED="$V1"
E="$T/esp/EFI/Linux"
versions() { ls "$T/top/@sys" | sort | tr '\n' ' '; }
staged() { python3 -c "import json;print(json.load(open('$T/state/state.json')).get('staged') or '')"; }
field() { python3 -c "import json;print(json.load(open('$T/state/state.json')).get('$1'))"; }

echo "1. A first update"
"$BIN" update > "$T/out1" 2>&1 || { cat "$T/out1"; fail "update ran"; }
V2=$(staged)
check "a new version was prepared" '[ -n "$V2" ] && [ -d "$T/top/@sys/$V2" ]'
check "its startup image waits, not yet active" '[ -f "$E/discovery-$V2.efi.staged" ] && ! ls $E | grep -q "discovery-$V2+"'
check "the waiting image matches the one built" 'cmp -s "$E/discovery-$V2.efi.staged" "$T/top/@sys/$V2/boot/discovery.efi"'
check "the running system was not touched" '[ ! -e "$R/usr/lib/release" ] && [ "$(cat $R/etc/discovery/pin)" = "2026/10/29" ] && ! grep -q Color "$R/etc/pacman.conf"'
N="$T/top/@sys/$V2"
check "the new version knows its own name" '[ "$(cat $N/etc/discovery/version)" = "$V2" ] && grep -q "rootflags=subvol=@sys/$V2 " "$N/etc/kernel/cmdline"'
check "the new version keeps the disk unlock settings" 'grep -q "rd.luks.name=abc=discovery root=UUID=fff" "$N/etc/kernel/cmdline"'
check "the new version uses the new package date" '[ "$(cat $N/etc/discovery/pin)" = "$PIN_NEW" ] && grep -q "archive/$PIN_NEW/" "$N/etc/pacman.d/mirrorlist"'
check "the update itself was applied" '[ "$(cat $N/usr/lib/release)" = 1 ]'
check "output tells the person to restart" 'grep -q "Restart the computer" "$T/out1"'

echo "2. Changes made before restarting are carried over"
echo "samdt" > "$R/etc/hostname"
sed -i 's/OLDHASH/NEWHASH/' "$R/etc/shadow"
echo "wifi-secret" > "$R/etc/NetworkManager/system-connections/home.nmconnection"
chmod 600 "$R/etc/NetworkManager/system-connections/home.nmconnection"
echo "sam:x:1001:1001:Sam:/home/sam:/bin/bash" >> "$R/etc/passwd"
check "installing packages now is refused" '! "$BIN" guard 2>/dev/null'
check "but not inside the update itself" 'DISCOVERY_STAGING=1 "$BIN" guard'
"$BIN" finalize || fail "finalize ran"
check "the startup image is active with three attempts" '[ -f "$E/discovery-$V2+3.efi" ] && [ ! -e "$E/discovery-$V2.efi.staged" ]'
check "hostname change carried over" '[ "$(cat $N/etc/hostname)" = samdt ]'
check "new Wi-Fi network carried over with its permissions" '[ "$(cat $N/etc/NetworkManager/system-connections/home.nmconnection)" = wifi-secret ] && [ "$(stat -c %a $N/etc/NetworkManager/system-connections/home.nmconnection)" = 600 ]'
check "password change and the new system account both present" 'grep -q "^al:NEWHASH:" "$N/etc/shadow" && grep -q "^newsvc:" "$N/etc/shadow" && [ "$(stat -c %a $N/etc/shadow)" = 600 ]'
check "new user and new system account both present" 'grep -q "^sam:" "$N/etc/passwd" && grep -q "^newsvc:" "$N/etc/passwd"'
check "settings changed by the update itself are kept" 'grep -q Color "$N/etc/pacman.conf" && [ -f "$N/etc/hostname.example" ]'
check "package date not overwritten by the carry-over" '[ "$(cat $N/etc/discovery/pin)" = "$PIN_NEW" ]'
check "nothing waiting any more" '[ -z "$(staged)" ]'
check "finalize again is harmless" '"$BIN" finalize && [ -f "$E/discovery-$V2+3.efi" ]'

echo "3. After a good start"
export DISCOVERY_BOOTED="$V2"; R="$N"
mkdir -p "$T/state/app-drive-in/objects"; echo x > "$T/state/app-drive-in/objects/1"   # the power went during a copy from a USB drive
"$BIN" cleanup --after-boot
check "no clean-up while the version is unproven" '[ -d "$T/state/etc-base/$V2" ]'
mv "$E/discovery-$V2+3.efi" "$E/discovery-$V2.efi"   # the boot loader marks it good
"$BIN" cleanup --after-boot
check "what a cut copy from a USB drive left is cleared" '[ ! -e "$T/state/app-drive-in" ]'
check "carry-over record removed once proven" '[ ! -d "$T/state/etc-base/$V2" ]'
check "both versions kept" '[ "$(versions)" = "$V1 $V2 " ]'
check "up to date now" '"$BIN" update 2>&1 | grep -q "up to date"'
check "status lists the running version" '"$BIN" status | grep -q "Running now"'

echo "4. A failed update leaves nothing behind"
mkday "$(date -u -d "@$((TODAY - 2 * 86400))" +%Y/%m/%d)"
before="$(versions)"
check "the failure is reported" '! FAKE_FAIL=1 "$BIN" update --latest > "$T/out4" 2>&1 && grep -q "Nothing was changed" "$T/out4"'
check "no half-made version remains" '[ "$(versions)" = "$before" ] && [ -z "$(staged)" ] && ! ls $E | grep -q staged && [ -z "$(ls $T/state/etc-base 2>/dev/null)" ]'
# The weekly run in the background, cut short the same way (5.56).
if FAKE_FAIL=1 "$BIN" update --latest --background > "$T/out4b" 2>&1; then rc4=0; else rc4=$?; fi
if grep -q "^Skipped" "$T/out4b"; then
    echo "  (on battery or a metered connection here: the weekly-update checks are left out)"
else
    check "a weekly update cut short asks for one more go" '[ "$rc4" = 75 ] && grep -q "tried once more" "$T/out4b"'
    if FAKE_FAIL=1 "$BIN" update --latest --background > /dev/null 2>&1; then rc4=0; else rc4=$?; fi
    check "a second failure is left for next week" '[ "$rc4" = 1 ] && [ "$(versions)" = "$before" ] && [ -z "$(staged)" ]'
fi

echo "5. More updates: earlier versions are kept as fallbacks"
sleep 1; "$BIN" update --latest > /dev/null 2>&1 || fail "second update"
V3=$(staged); "$BIN" finalize; mv "$E/discovery-$V3+3.efi" "$E/discovery-$V3.efi"
export DISCOVERY_BOOTED="$V3"; "$BIN" cleanup --after-boot
check "three versions on disk" '[ "$(versions)" = "$V1 $V2 $V3 " ]'
check "release counter advanced through each version" '[ "$(cat $T/top/@sys/$V3/usr/lib/release)" = 2 ]'
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "third update"
V4=$(staged)
check "nothing is removed while there are fewer than five" '[ -d "$T/top/@sys/$V1" ] && [ -e "$E/discovery-$V1.efi" ]'
"$BIN" finalize; mv "$E/discovery-$V4+3.efi" "$E/discovery-$V4.efi"
export DISCOVERY_BOOTED="$V4"; "$BIN" cleanup --after-boot
check "four versions now" '[ "$(versions)" = "$V1 $V2 $V3 $V4 " ]'
check "one startup image per version" '[ "$(ls $E | wc -l)" = 4 ]'

echo "6. An update that will not start"
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "fourth update"
V5=$(staged); "$BIN" finalize
mv "$E/discovery-$V5+3.efi" "$E/discovery-$V5+0-3.efi"   # three failed starts
"$BIN" cleanup --after-boot                              # back in V4
check "the broken version is removed" '[ ! -d "$T/top/@sys/$V5" ] && ! ls $E | grep -q "$V5"'
check "and remembered so the person can be told" 'field failed | grep -q "$V5"'

echo "7. Going back by choice"
"$BIN" back > "$T/out7" 2>&1 || { cat "$T/out7"; fail "back ran"; }
check "the previous version is chosen" '[ "$(field chosen)" = "$V3" ]'
check "the version left behind is marked" 'field rejected | grep -q "$V4"'
export DISCOVERY_BOOTED="$V3"; "$BIN" cleanup --after-boot
check "the rejected version is removed after going back" '[ ! -d "$T/top/@sys/$V4" ]'
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update after going back"
V6=$(staged); "$BIN" finalize
check "a later update clears the choice" '[ "$(field chosen)" = None ]'
check "the update is based on the version gone back to" '[ "$(cat $T/top/@sys/$V6/usr/lib/release)" = 3 ]'
mv "$E/discovery-$V6+3.efi" "$E/discovery-$V6.efi"; export DISCOVERY_BOOTED="$V6"

echo "8. Cancelling a waiting update"
sleep 1; "$BIN" update --force > /dev/null 2>&1; V7=$(staged)
"$BIN" update --cancel > /dev/null
check "cancel removes it completely" '[ ! -d "$T/top/@sys/$V7" ] && [ -z "$(staged)" ] && ! ls $E | grep -q "$V7"'
# A shutdown that lost power right after the switch: the record still says
# "waiting" for the version that is now running.
python3 -c "import json;p='$T/state/state.json';s=json.load(open(p));s['staged']='$V6';json.dump(s,open(p,'w'))"
"$BIN" update --cancel > /dev/null
check "cancel never removes the running version" '[ -d "$T/top/@sys/$V6" ] && [ -e "$E/discovery-$V6.efi" ] && [ -z "$(staged)" ]'
# A preparation that was cut short after its startup image was copied over.
VX=20991231.235959
btrfs subvolume snapshot "$T/top/@sys/$V6" "$T/top/@sys/$VX" > /dev/null; cp "$E/discovery-$V6.efi" "$E/discovery-$VX.efi.staged"
"$BIN" cleanup > /dev/null
check "what a preparation that was cut short left behind is cleaned up" '[ "$(versions)" = "$V1 $V2 $V3 $V6 " ] && ! ls $E | grep -q "$VX"'
# A clean-up that was stopped after removing a version and before writing
# that down: the record still lists a version that is gone, and Ground
# Control, which reads its list from the record, would offer it for ever.
python3 -c "import json;p='$T/state/state.json';s=json.load(open(p));s['versions'].append({'id':'20200101.000000','created':1,'pin':'2020/01/01','parent':None,'origin':'update'});s['proven']['20200101.000000']=1;s['rejected'].append('20200101.000000');json.dump(s,open(p,'w'))"
mkdir -p "$T/state/etc-base/20200101.000000"; echo "kept for a version that is gone" > "$T/state/etc-base/20200101.000000/shadow"
"$BIN" cleanup > /dev/null
check "a version that is gone from the drive is no longer in the record" '! grep -q 20200101.000000 "$T/state/state.json"'
check "nor are the settings that were kept for it" '[ ! -e "$T/state/etc-base/20200101.000000" ]'
check "and every version that is there still is" '[ "$(versions)" = "$V1 $V2 $V3 $V6 " ] && grep -q "\"$V2\"" "$T/state/state.json" && grep -q "\"$V3\"" "$T/state/state.json" && grep -q "\"$V6\"" "$T/state/state.json"'

echo "8b. Power lost right after the switch, and the old version started once more"
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update before the cut switch"
X=$(staged); "$BIN" finalize
python3 -c "import json;p='$T/state/state.json';s=json.load(open(p));s['staged']='$X';s['chosen']='$V6';json.dump(s,open(p,'w'))"
echo "after-the-cut" > "$T/top/@sys/$V6/etc/hostname"
check "a setting changed there still comes along" '"$BIN" finalize && [ -z "$(staged)" ] && [ "$(field chosen)" = None ] && [ "$(cat $T/top/@sys/$X/etc/hostname)" = after-the-cut ]'
rm -f "$E/discovery-$X+3.efi"; "$BIN" cleanup > /dev/null
check "and that version is gone again" '[ "$(versions)" = "$V1 $V2 $V3 $V6 " ]'

echo "9. Startup image rebuilt in place"
head -c 9700000 /dev/urandom > "$T/rebuilt.efi"
DISCOVERY_UKI="$T/rebuilt.efi" "$BIN" publish-startup-image > /dev/null
check "it replaces the running version's image under the same name" 'cmp -s "$T/rebuilt.efi" "$E/discovery-$V6.efi" && ! ls "$E" | grep -q "\.tmp$"'
check "an update in progress places its own image instead" 'DISCOVERY_STAGING=1 DISCOVERY_UKI=/nonexistent "$BIN" publish-startup-image'

echo "10. Startup image missing after the package step"
sleep 1
check "it is built explicitly" 'FAKE_NO_UKI=1 "$BIN" update --force > /dev/null 2>&1 && [ "$(stat -c %s $E/discovery-$(staged).efi.staged)" = 9600000 ]'
"$BIN" update --cancel > /dev/null

echo "11. Five versions at most, and going back more than one"
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update to a fifth version"
V8=$(staged); "$BIN" finalize; mv "$E/discovery-$V8+3.efi" "$E/discovery-$V8.efi"
export DISCOVERY_BOOTED="$V8"; "$BIN" cleanup --after-boot
check "five versions are kept" '[ "$(versions)" = "$V1 $V2 $V3 $V6 $V8 " ]'
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update to a sixth version"
V9=$(staged)
check "the oldest made room before a sixth appeared" '[ ! -d "$T/top/@sys/$V1" ] && [ ! -e "$E/discovery-$V1.efi" ]'
"$BIN" finalize; mv "$E/discovery-$V9+3.efi" "$E/discovery-$V9.efi"
export DISCOVERY_BOOTED="$V9"; "$BIN" cleanup --after-boot
check "still five versions" '[ "$(versions)" = "$V2 $V3 $V6 $V8 $V9 " ] && [ "$(ls $E | wc -l)" = 5 ]'
check "going back further than there are versions is refused" '! "$BIN" back 9 > /dev/null 2>&1'
"$BIN" back 2 > /dev/null || fail "back 2 ran"
check "back 2 chooses the version two before this one" '[ "$(field chosen)" = "$V6" ]'
check "until the restart, installing is refused: the version being left goes away" '! "$BIN" guard 2> "$T/out11" && grep -q "goes back" "$T/out11"'
rm "$T/run/going-back"                                    # a restart empties /run
export DISCOVERY_BOOTED="$V6"; "$BIN" cleanup --after-boot
R6="$T/top/@sys/$V6"

echo "12. Undoing a change made with the package manager"
check "nothing to undo at first" '"$BIN" undo --list | grep -q "Nothing to undo"'
DISCOVERY_WHAT="pacman -S htop" "$BIN" guard 2> "$T/out12" || fail "guard ran"
check "a copy is taken before the change" '[ "$(ls $T/top/@undo | wc -l)" = 1 ] && grep -q "discovery undo" "$T/out12"'
check "the copy is read-only" '! touch "$T/top/@undo/$(ls $T/top/@undo)/x" 2>/dev/null'
touch "$R6/usr/bin/htop"; echo "colors" > "$R6/etc/htoprc"       # what the package manager did
"$BIN" guard --after
echo "renamed-later" > "$R6/etc/hostname"                         # what the person did afterwards
check "the change is listed by its command" '"$BIN" undo --list | grep -q "pacman -S htop"'
cp "$R6/etc/fstab" "$T/fstab" 2>/dev/null || : > "$T/fstab"
printf '%s\n' 'UUID=12-34  /mnt/My\040Files  ext4  defaults,nofail  0 2  # discovery-drive' >> "$R6/etc/fstab"; mkdir -p "$R6/mnt/My Files"
sleep 1; "$BIN" undo > "$T/out12b" 2>&1 || { cat "$T/out12b"; fail "undo ran"; }
VU=$(staged); U="$T/top/@sys/$VU"
check "the undone version lacks what was installed" '[ -n "$VU" ] && [ ! -e "$U/usr/bin/htop" ] && [ ! -e "$U/etc/htoprc" ]'
check "the running system still has it" '[ -e "$R6/usr/bin/htop" ]'
check "the undone version has its own name and startup image" '[ "$(cat $U/etc/discovery/version)" = "$VU" ] && grep -q "subvol=@sys/$VU " "$U/etc/kernel/cmdline" && [ -f "$E/discovery-$VU.efi.staged" ]'
check "installing more is refused until the restart" '! "$BIN" guard 2>/dev/null'
"$BIN" finalize
check "settings changed after the package change are carried over" '[ "$(cat $U/etc/hostname)" = renamed-later ]'
check "a drive opened at startup since then has its folder" 'grep -q My "$U/etc/fstab" && [ -d "$U/mnt/My Files" ]'
cp "$T/fstab" "$R6/etc/fstab"
check "settings the package change made are not" '[ ! -e "$U/etc/htoprc" ]'
"$BIN" update --cancel > /dev/null 2>&1 || true
rm -f "$E/discovery-$VU+3.efi"; "$BIN" cleanup > /dev/null   # drop the undone version again
check "the undo test version is gone" '[ ! -d "$U" ]'

echo "13. Listing and removing what was added"
printf 'base\nlinux\n' > "$T/state/base-packages"
printf 'base\nlinux\nhtop\n' > "$T/explicit"; export DISCOVERY_EXPLICIT="$T/explicit"
check "added lists only what is not part of the base" '"$BIN" added | grep -q "^  htop$" && ! "$BIN" added | grep -q "^  linux$"'
check "reset asks first and stops without the word" 'echo no | "$BIN" reset | grep -q "Nothing was changed" && [ -z "$(staged)" ]'
sleep 1; DISCOVERY_YES=1 "$BIN" reset > "$T/out13" 2>&1 || { cat "$T/out13"; fail "reset ran"; }
VR=$(staged)
check "reset prepares a version without the added package" '[ -n "$VR" ] && [ ! -e "$T/top/@sys/$VR/usr/bin/htop" ] && [ -e "$R6/usr/bin/htop" ]'
"$BIN" update --cancel > /dev/null

echo "14. Secure Boot signing"
mkdir -p "$T/keys/db"; touch "$T/keys/db/db.key"
cat > "$T/fake-sbctl" <<'SB'
#!/usr/bin/env bash
[ -z "${FAKE_SIGN_FAIL:-}" ] || { echo "sbctl: no keys" >&2; exit 1; }
if [ "$1" = sign ] && [ "$2" = -o ]; then cp "$4" "$3"; printf SIGNED >> "$3"; exit 0; fi
if [ "$1" = sign ]; then tail -c 6 "$2" | grep -q SIGNED || printf SIGNED >> "$2"; exit 0; fi
exit 0
SB
chmod +x "$T/fake-sbctl"
export DISCOVERY_SBCTL="$T/fake-sbctl" DISCOVERY_SBKEYS="$T/keys"
mkdir -p "$R6/usr/lib/systemd/boot/efi"; echo loader > "$R6/usr/lib/systemd/boot/efi/systemd-bootx64.efi"
sleep 1; "$BIN" update --force > "$T/out14" 2>&1 || { cat "$T/out14"; fail "signed update ran"; }
VS=$(staged)
check "the waiting startup image is signed" '[ "$(tail -c 6 $E/discovery-$VS.efi.staged)" = SIGNED ]'
check "a signed copy of the boot loader is made in the new version" '[ "$(tail -c 6 $T/top/@sys/$VS/usr/lib/systemd/boot/efi/systemd-bootx64.efi.signed)" = SIGNED ]'
"$BIN" update --cancel > /dev/null
sleep 1
check "an update that cannot be signed is not kept" '! FAKE_SIGN_FAIL=1 "$BIN" update --force > "$T/out14b" 2>&1 && grep -q "could not be signed" "$T/out14b" && [ -z "$(staged)" ] && ! ls $E | grep -q staged'
head -c 9700001 /dev/urandom > "$T/rebuilt2.efi"
DISCOVERY_UKI="$T/rebuilt2.efi" "$BIN" publish-startup-image > /dev/null
check "an image rebuilt in place is signed too" '[ "$(tail -c 6 $E/discovery-$V6.efi)" = SIGNED ]'
unset DISCOVERY_SBCTL DISCOVERY_SBKEYS

echo "15. Pinned versions"
pins() { python3 -c "import json;print(' '.join(p['kind']+':'+p['id'] for p in json.load(open('$T/state/state.json')).get('pins',[])))"; }
"$BIN" pin before the big change > /dev/null || fail "pin ran"
check "the running version is pinned by hand, with its name" '[ "$(pins)" = "manual:$V6" ] && "$BIN" status | grep "$V6" | grep -q "kept: Pinned: before the big change"'
PV=()
for n in 1 2 3 4 5 6; do
  sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update $n after pinning"
  X=$(staged); "$BIN" finalize; mv "$E/discovery-$X+3.efi" "$E/discovery-$X.efi"
  export DISCOVERY_BOOTED="$X"; "$BIN" cleanup --after-boot; PV+=("$X")
done
check "the pinned version outlives six more updates" '[ -d "$T/top/@sys/$V6" ] && [ -e "$E/discovery-$V6.efi" ]'
check "and does not use up one of the five places" '[ "$(ls $T/top/@sys | wc -l)" = 6 ]'
check "no checkpoint yet: nothing has been in use for two weeks" '! pins | grep -q checkpoint'
# Sixteen days later the newest version that has proven itself becomes the checkpoint.
DISCOVERY_TIME_SHIFT=$((16 * 86400)) "$BIN" cleanup --after-boot
CP=$(pins | tr ' ' '\n' | grep '^checkpoint:' | cut -d: -f2)
check "after two weeks a checkpoint is chosen automatically" '[ "$CP" = "${PV[5]}" ]'
check "the checkpoint stays put for a month" 'DISCOVERY_TIME_SHIFT=$((40 * 86400)) "$BIN" cleanup --after-boot; [ "$(pins | tr " " "\n" | grep "^checkpoint:" | cut -d: -f2)" = "$CP" ]'
# A password changed today reaches the pinned versions.
sed -i 's/^al:[^:]*:/al:TODAYSHASH:/' "$T/top/@sys/${PV[5]}/etc/shadow"
"$BIN" finalize
check "a changed password is carried into pinned versions" 'grep -q "^al:TODAYSHASH:" "$T/top/@sys/$V6/etc/shadow" && [ "$(stat -c %a $T/top/@sys/$V6/etc/shadow)" = 600 ]'
check "unpin lists what is pinned" '"$BIN" unpin | grep -q "Pinned: before the big change"'
"$BIN" unpin 1 > /dev/null || fail "unpin ran"
"$BIN" cleanup > /dev/null
check "an unpinned old version is cleaned up like any other" '[ ! -d "$T/top/@sys/$V6" ] && ! pins | grep -q manual'

echo "15b. An update that cannot be switched to"
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update before the stuck switch"
X=$(staged)
# Something in the way of its startup entry: the switch fails at every shutdown.
mkdir -p "$E/discovery-$X+3.efi/in-the-way"
check "a failed switch keeps the update waiting" '! "$BIN" finalize 2>/dev/null && [ "$(staged)" = "$X" ]'
check "also at the next shutdown" '! "$BIN" finalize 2>/dev/null && [ "$(staged)" = "$X" ] && grep -qx 2 <(head -n1 "$T/state/switch-failed")'
check "after three shutdowns it is set aside, with the reason kept" '! "$BIN" finalize 2>/dev/null && [ -z "$(staged)" ] && [ ! -d "$T/top/@sys/$X" ] && grep -qx "set aside" <(head -n1 "$T/state/switch-failed") && grep -q "startup partition" "$T/state/switch-failed"'
rm -rf "$E/discovery-$X+3.efi"
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update after the stuck switch"
X=$(staged); "$BIN" finalize
check "the next update is switched to, and the note goes" '[ -f "$E/discovery-$X+3.efi" ] && [ ! -e "$T/state/switch-failed" ]'
mv "$E/discovery-$X+3.efi" "$E/discovery-$X.efi"; export DISCOVERY_BOOTED="$X"; "$BIN" cleanup --after-boot

echo "16. File history"
mkdir -p "$T/top/@home/al/Documents"; echo "first draft" > "$T/top/@home/al/Documents/notes.md"
"$BIN" home-snapshot; sleep 1
echo "second draft, longer" > "$T/top/@home/al/Documents/notes.md"
"$BIN" home-snapshot; sleep 1
"$BIN" home-snapshot
check "snapshots are taken and read-only" '[ "$(ls $T/top/@home-history | wc -l)" = 3 ] && ! touch "$T/top/@home-history/$(ls $T/top/@home-history | head -1)/x" 2>/dev/null'
# history/restore work on /home paths; point a symlink-free copy at the scratch home
check "history refuses paths outside home" '! "$BIN" history /etc/passwd 2>/dev/null'

echo "17. Reports to send land in one folder"
RH="$T/report-home"; mkdir -p "$RH"
R=$(HOME="$RH" "$BIN" failed-update --report)
check "the startup report goes to Downloads/discovery-reports, not loose in the home folder" '[ -f "$R" ] && [ "${R%/*}" = "$RH/Downloads/discovery-reports" ] && [ -z "$(find "$RH" -maxdepth 1 -type f)" ]'
check "the list of fixes keeps every line inside the window" '[ "$("$BIN" fix | awk "length > 90" | wc -l)" = 0 ] && "$BIN" fix | grep -qx "  discovery fix usb-wait"'

echo "18. An upgrade waiting for a restart"
sleep 1; "$BIN" update --force > /dev/null 2>&1 || fail "update before the waiting-upgrade check"
U=$(staged)
mkdir -p "$T/top/@sys/$U/usr/share/discovery"; echo '{"version": "99.1", "changes": ["x"]}' > "$T/top/@sys/$U/usr/share/discovery/release.json"
sleep 1
check "an update by hand leaves a waiting newer build alone, and says so" '"$BIN" update --force > "$T/out18" 2>&1 && [ "$(staged)" = "$U" ] && grep -q "DiscoveryOS 99.1 is waiting for a restart" "$T/out18"'
"$BIN" update --cancel > /dev/null
check "and it can still be dropped" '[ -z "$(staged)" ] && [ ! -d "$T/top/@sys/$U" ]'

echo "19. An upgrade on a day the package archive does not answer"
mkdir -p "$T/ov/usr/share/discovery"; echo '{"version": "99.2", "changes": ["x"]}' > "$T/ov/usr/share/discovery/release.json"
tar -cf "$T/ov.tar" -C "$T/ov" usr
RUNNING="$T/top/@sys/$DISCOVERY_BOOTED"
sleep 1
check "without the archive an upgrade cannot bring packages" '! DISCOVERY_ARCHIVE="file://$T/no-archive" "$BIN" update --add "$T/ov.tar" > "$T/out19a" 2>&1 && [ -z "$(staged)" ]'
sleep 1
check "with --files-only it is prepared all the same" 'DISCOVERY_ARCHIVE="file://$T/no-archive" "$BIN" update --add "$T/ov.tar" --files-only > "$T/out19" 2>&1 && [ -n "$(staged)" ]'
F=$(staged)
check "it carries the new build" 'grep -q 99.2 "$T/top/@sys/$F/usr/share/discovery/release.json" && [ -f "$E/discovery-$F.efi.staged" ]'
check "its packages and their date are the running version's" 'cmp -s "$RUNNING/usr/lib/release" "$T/top/@sys/$F/usr/lib/release" && cmp -s "$RUNNING/etc/discovery/pin" "$T/top/@sys/$F/etc/discovery/pin"'
"$BIN" update --cancel > /dev/null

echo "20. Package lists from GitHub"
# The running version gets real package sources and a list folder; a pretend GitHub holds one day.
printf '[options]\n[core]\n[extra]\n[multilib]\n' > "$RUNNING/etc/pacman.conf"
mkdir -p "$RUNNING/usr/lib/discovery/pacman/sync"
for r in core extra multilib; do echo "old $r" > "$RUNNING/usr/lib/discovery/pacman/sync/$r.db"; done
LD="$T/lists/$(date -u -d "@$((TODAY - 86400))" +%Y/%m/%d)"; mkdir -p "$LD"
for r in core extra multilib; do echo "new $r" > "$LD/$r.db"; done
(cd "$LD" && sha256sum core.db extra.db multilib.db > SHA256SUMS)
sleep 1
# The archive has nothing at all: the day is known from GitHub alone.
check "an update is prepared with the lists from GitHub" 'DISCOVERY_ARCHIVE="file://$T/no-archive" DISCOVERY_LISTS="file://$T/lists" "$BIN" update --latest --force > "$T/out20" 2>&1 && [ -n "$(staged)" ]'
L=$(staged)
check "the package manager was handed the lists and did not fetch them" '[ "$(tail -n1 "$T/top/@sys/$L/usr/lib/list-source")" = given ] && [ "$(cat "$T/top/@sys/$L/usr/lib/discovery/pacman/sync/extra.db")" = "new extra" ]'
check "the running version's lists were not touched" '[ "$(cat "$RUNNING/usr/lib/discovery/pacman/sync/extra.db")" = "old extra" ]'
"$BIN" update --cancel > /dev/null
echo "damaged" > "$LD/extra.db"; sleep 1
check "a list that does not match its checksum is not used: the package manager fetches as before" 'DISCOVERY_LISTS="file://$T/lists" "$BIN" update --latest --force > "$T/out20b" 2>&1 && L=$(staged) && [ "$(tail -n1 "$T/top/@sys/$L/usr/lib/list-source")" = refreshed ] && [ "$(cat "$T/top/@sys/$L/usr/lib/discovery/pacman/sync/extra.db")" = "old extra" ]'
"$BIN" update --cancel > /dev/null
touch "$T/damaged.pkg"; sleep 1
check "a package cut short by a power cut is fetched again within the same update" 'FAKE_DAMAGED="$T/damaged.pkg" "$BIN" update --latest --force > "$T/out20c" 2>&1 && [ -n "$(staged)" ] && [ ! -e "$T/damaged.pkg" ]'
"$BIN" update --cancel > /dev/null

echo "21. Arch's news says an update needs a step by hand"
# The running version is two days behind what an update would bring, and
# Arch's news (a file here) has a note from the day between.
date -u -d "@$((TODAY - 5 * 86400))" +%Y/%m/%d > "$RUNNING/etc/discovery/pin"
cat > "$T/news.xml" <<NEWS
<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0"><channel><title>Arch Linux: Recent news updates</title><link>https://archlinux.org/news/</link>
<item><title>discovery-test-firmware &gt;= 1.2-3 upgrade requires manual intervention</title><link>https://archlinux.org/news/discovery-test-firmware/</link><description>&lt;p&gt;Remove it first.&lt;/p&gt;</description><pubDate>$(date -u -R -d "@$((TODAY - 4 * 86400))")</pubDate></item>
</channel></rss>
NEWS
export DISCOVERY_NEWS_URL="file://$T/news.xml"
news() { python3 -c "import json;print(len(json.load(open('$T/state/news.json')).get('$1') or []))" 2>/dev/null || echo 0; }
sleep 1
check "the update waits, and says how to go ahead" '"$BIN" update > "$T/out21" 2>&1 && [ -z "$(staged)" ] && grep -q "discovery-test-firmware >= 1.2-3 upgrade requires manual intervention" "$T/out21" && grep -q "https://archlinux.org/news/discovery-test-firmware/" "$T/out21" && grep -q "discovery update --anyway" "$T/out21"'
check "what it waits on is recorded for the notice and Ground Control" '[ "$(news held)" = 1 ] && [ "$(news passed)" = 0 ]'
sleep 1
check "a newer DiscoveryOS build still comes, with the packages left as they are" '"$BIN" update --add "$T/ov.tar" > "$T/out21b" 2>&1 && F=$(staged) && [ -n "$F" ] && grep -q 99.2 "$T/top/@sys/$F/usr/share/discovery/release.json" && cmp -s "$RUNNING/etc/discovery/pin" "$T/top/@sys/$F/etc/discovery/pin" && grep -q "update --anyway" "$T/out21b"'
"$BIN" update --cancel > /dev/null
sleep 1
check "a feed that cannot be read holds what was found before" 'DISCOVERY_NEWS_URL="file://$T/no-news.xml" "$BIN" update > "$T/out21c" 2>&1 && [ -z "$(staged)" ]'
check "--anyway goes ahead and settles the note" '"$BIN" update --anyway > "$T/out21d" 2>&1 && F=$(staged) && [ -n "$F" ] && [ "$(cat "$T/top/@sys/$F/etc/discovery/pin")" = "$PIN_NEW" ] && [ "$(news held)" = 0 ] && [ "$(news passed)" = 1 ]'
"$BIN" update --cancel > /dev/null
sleep 1
check "from then on the same note holds nothing" '"$BIN" update > "$T/out21e" 2>&1 && [ -n "$(staged)" ]'
"$BIN" update --cancel > /dev/null
: > "$T/state/news.json"; sleep 1
check "without a readable feed and nothing found before, updating is as ever" 'DISCOVERY_NEWS_URL="file://$T/no-news.xml" "$BIN" update > "$T/out21f" 2>&1 && [ -n "$(staged)" ]'
"$BIN" update --cancel > /dev/null
unset DISCOVERY_NEWS_URL

echo "22. The running version lost its note of the package date"
mv "$RUNNING/etc/discovery/pin" "$T/pin.kept"; sleep 1
check "an update still comes, and the new version has its note again" '"$BIN" update --force > "$T/out22" 2>&1 && F=$(staged) && [ -n "$F" ] && grep -Eqx "[0-9]{4}/[0-9]{2}/[0-9]{2}" "$T/top/@sys/$F/etc/discovery/pin"'
"$BIN" update --cancel > /dev/null
mv "$T/pin.kept" "$RUNNING/etc/discovery/pin"

echo "23. A startup image rebuilt while the boot partition is nearly full"
used=$(du -sb "$T/esp" | cut -f1); before=$(ls "$T/esp/EFI/Linux" | wc -l)
mkdir "$T/small"; mount -t tmpfs -o "size=$((used + 6000000))" tmpfs "$T/small"
cp -a "$T/esp/." "$T/small/"
head -c 9700000 /dev/urandom > "$T/rebuilt3.efi"
check "older versions make room for it" '[ "$before" -gt 2 ] && DISCOVERY_ESP="$T/small" DISCOVERY_UKI="$T/rebuilt3.efi" "$BIN" publish-startup-image > /dev/null'
check "the running version has the new one, and a version to go back to is left" '[ "$(find "$T/small/EFI/Linux" -name "*.efi" | wc -l)" -ge 2 ] && find "$T/small/EFI/Linux" -name "*.efi" -exec cmp -s {} "$T/rebuilt3.efi" \; -print | grep -q "discovery-$(basename "$RUNNING")"'
umount "$T/small"

echo
echo "All $pass checks passed."
