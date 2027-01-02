#!/usr/bin/env bash
# Rehearses dividing up a drive on image files: install next to Windows
# (a real NTFS filesystem is made smaller), into free space, in place of one
# partition, by hand, and erasing the whole drive. Needs root, sfdisk,
# sgdisk and ntfs-3g. Nothing outside the scratch folder is touched.
# shellcheck disable=SC2016,SC2034,SC2086,SC2317,SC2329,SC2015,SC2001
set -euo pipefail
# shellcheck source=tests/whole-grep.sh
. "$(dirname "$0")/whole-grep.sh"
BIN="$(readlink -f "${1:-$(dirname "$0")/../target/debug/discovery-installer}")"
for tool in sfdisk sgdisk ntfsresize mkntfs; do
  command -v "$tool" >/dev/null || { echo "  skipped: $tool is not installed here"; exit 0; }
done
T="$(mktemp -d /tmp/discovery-disk-test.XXXXXX)"
pass=0
ok() { pass=$((pass + 1)); printf '  ok   %s\n' "$1"; }
fail() { printf '  FAIL %s\n' "$1"; [ -f /var/log/discovery-install.log ] && tail -12 /var/log/discovery-install.log; exit 1; }
check() { if eval "$2"; then ok "$1"; else fail "$1   [$2]"; fi; }
cleanup() { losetup -j "$T/disk.img" 2>/dev/null | cut -d: -f1 | xargs -r -n1 losetup -d 2>/dev/null || true; rm -rf "$T"; }
trap cleanup EXIT
mkdir -p "$T/source/usr"
ESPFS=""; grep -qw vfat /proc/filesystems || ESPFS=ext4

# A 64 GB drive laid out the way Windows does it: startup partition,
# reserved space, Windows itself, and a recovery partition at the end.
# SHIFT: Windows starts this many sectors after a whole mebibyte, as on a
# cloned drive.
SHIFT=0
windows_drive() {
  rm -f "$T/disk.img"; truncate -s 64G "$T/disk.img"
  sgdisk -a 2048 -n 1:1M:+100M -t 1:ef00 -c 1:"EFI system partition" -n 2:0:+16M -t 2:0c01 \
         -n 4:$((239616+62*2097152)):+900M -t 4:2700 "$T/disk.img" >/dev/null
  sgdisk -a 1 -n 3:$((239616+SHIFT)):$((239616+62*2097152-1)) -t 3:0700 -c 3:"Basic data partition" "$T/disk.img" >/dev/null
  local l; l=$(losetup --find --show -o $((1<<20)) --sizelimit $((100<<20)) "$T/disk.img"); mkfs.fat -F 32 "$l" >/dev/null 2>&1 || mkfs.ext4 -q -F "$l"; losetup -d "$l"
  l=$(losetup --find --show -o $(((117<<20)+SHIFT*512)) --sizelimit $(((62<<30)-SHIFT*512)) "$T/disk.img"); mkntfs -Q -q -L Windows "$l" >/dev/null
  # Some files, so that Windows has a size it cannot go below.
  if command -v ntfs-3g >/dev/null && mkdir -p "$T/mnt" && ntfs-3g "$l" "$T/mnt" 2>/dev/null; then
    head -c 300000000 /dev/urandom > "$T/mnt/pagefile.sys"; echo "holiday photos" > "$T/mnt/photos.txt"; umount "$T/mnt"
  fi
  losetup -d "$l"
}
probe() { "$BIN" --probe-disk "$T/disk.img"; }
table() { sfdisk --json "$T/disk.img"; }
part() { table | python3 -c "import json,sys;p=json.load(sys.stdin)['partitiontable']['partitions'];q=[x for x in p if x['node'].endswith('$1')];print(q[0]['$2'] if q else '')"; }
count() { table | python3 -c "import json,sys;print(len(json.load(sys.stdin)['partitiontable']['partitions']))"; }
run() { # run PLAN-JSON  ->  sets OUT, and RC
  local json; json=$(cat <<JSON
{"disk":"$T/disk.img","full_name":"A","username":"sam","hostname":"pc","password":"correct horse","encrypt":false,"autologin":false,
 "timezone":"UTC","locale":"en_US.UTF-8","kb_layout":"us","kb_variant":"","kb_name":"English (US)","plan":$1,
 "test":{"esp_dev":"","root_dev":"","source":"$T/source","work":"$T/work","esp_fs":"$ESPFS","image":true,"disk_only":true}}
JSON
)
  RC=0; OUT=$(printf '%s' "$json" | "$BIN" --backend 2>&1) || RC=$?
}
plan() { probe | python3 -c "
import json,sys
d=json.load(sys.stdin); MIB=1<<20; GIB=1<<30
$1
print(json.dumps(plan))"; }

echo "1. Reading a drive with Windows on it"
windows_drive
P="$(probe)"
check "the drive is read" 'echo "$P" | grep -q "\"table\":\"gpt\""'
check "Windows is recognised" 'echo "$P" | grep -q "\"fstype\":\"ntfs\""'
MIN=$(echo "$P" | python3 -c "import json,sys;print([p for p in json.load(sys.stdin)['parts'] if p['number']==3][0]['ntfs_min'])")
check "how small Windows can go is measured" '[ "$MIN" -gt 100000000 ] && [ "$MIN" -lt 5000000000 ]'

echo "2. Installing next to Windows"
PLAN=$(plan "
p=[x for x in d['parts'] if x['number']==3][0]
room=30*GIB; end=(p['start']+p['size'])//MIB*MIB; fs=end-room
plan={'mode':'alongside','shrink':{'part':{'number':3,'start':p['start'],'size':p['size']},'new_size':fs-p['start']},
      'create':[{'start':fs,'size':GIB,'role':'esp'},{'start':fs+GIB,'size':room-GIB,'role':'root'}]}")
PLAN_BESIDE=$PLAN
run "$PLAN"
check "the helper finishes" '[ "$RC" = 0 ] && echo "$OUT" | grep -q "^RESULT /dev/loop"'
check "Windows is 32 GB now" '[ "$(part img3 size)" = "$((32*2097152))" ]'
check "Windows still starts where it did" '[ "$(part img3 start)" = "239616" ]'
check "the recovery partition is untouched" '[ "$(part img4 size)" = "$((900*2048))" ]'
check "two partitions were added" '[ "$(count)" = 6 ]'
check "the startup partition is 1 GB, right after Windows" '[ "$(part img5 size)" = 2097152 ] && [ "$(part img5 start)" = "$((239616+32*2097152))" ]'
check "it is marked as a startup partition" 'part img5 type | grep -qi C12A7328'
check "DiscoveryOS gets the other 29 GB" '[ "$(part img6 size)" = "$((29*2097152))" ]'
check "DiscoveryOS ends where Windows used to" '[ "$(( $(part img6 start) + $(part img6 size) ))" = "$((239616+62*2097152))" ]'
L=$(losetup --find --show -o $((117<<20)) --sizelimit $((32<<30)) "$T/disk.img")
check "Windows is still a sound filesystem (it checks itself at its next start)" 'ntfsresize --info --force --no-progress-bar "$L" 2>&1 | grep -q "You might resize"'
if command -v ntfs-3g >/dev/null && ntfs-3g -o ro "$L" "$T/mnt" 2>/dev/null; then
  check "the Windows files are still there" '[ "$(cat "$T/mnt/photos.txt")" = "holiday photos" ] && [ "$(stat -c %s "$T/mnt/pagefile.sys")" = 300000000 ]'
  umount "$T/mnt"
fi
losetup -d "$L"
L=$(losetup --find --show -o $(( (239616+32*2097152)*512 )) --sizelimit $((1<<30)) "$T/disk.img")
check "the new startup partition is formatted" 'blkid -p "$L" | grep -Eq "vfat|ext4"'
losetup -d "$L"

echo "2b. The same on a cloned drive, where Windows starts between two mebibytes"
SHIFT=63; windows_drive
PLAN=$(plan "
p=[x for x in d['parts'] if x['number']==3][0]
room=30*GIB; end=(p['start']+p['size'])//MIB*MIB; fs=end-room
plan={'mode':'alongside','shrink':{'part':{'number':3,'start':p['start'],'size':p['size']},'new_size':fs-p['start']},
 'create':[{'start':fs,'size':2*GIB,'role':'esp'},{'start':fs+2*GIB,'size':room-2*GIB,'role':'root'}]}")
run "$PLAN"
check "the plan was carried out" '[ "$RC" = 0 ]'
check "Windows ends exactly where the new space starts" '[ "$(part img3 start)" = 239679 ] && [ "$(part img3 size)" = $((32*2097152-63)) ]'
L=$(losetup --find --show -o $(((117<<20)+63*512)) --sizelimit $(((32<<30)-63*512)) "$T/disk.img")
check "Windows is still a sound filesystem there" 'ntfsresize --info --force --no-progress-bar "$L" 2>&1 | grep -q "You might resize"'
losetup -d "$L"
SHIFT=0

echo "3. Refusing what would do harm"
windows_drive
run "$(echo "$PLAN" | sed 's/"new_size": [0-9]*/"new_size": 104857600/')"
check "Windows is not shrunk below what it holds" '[ "$RC" != 0 ] && [ "$(part img3 size)" = "$((62*2097152))" ]'
run "$(echo "$PLAN" | python3 -c "import json,sys;p=json.load(sys.stdin);p['create'][1]['size']+=2<<30;print(json.dumps(p))")"
check "a partition that would run into the recovery partition is refused" '[ "$RC" != 0 ] && [ "$(count)" = 4 ]'
run "$(echo "$PLAN" | python3 -c "import json,sys;p=json.load(sys.stdin);p['shrink']['part']['size']-=512;print(json.dumps(p))")"
check "a plan made for a different drive layout is refused" '[ "$RC" != 0 ] && echo "$OUT" | grep -q "has changed"'
check "nothing was written by the refused plans" '[ "$(part img3 size)" = "$((62*2097152))" ] && [ "$(count)" = 4 ]'

echo "4. In place of one partition"
PLAN=$(plan "
p=[x for x in d['parts'] if x['number']==3][0]
s=-(-p['start']//MIB)*MIB; e=(p['start']+p['size'])//MIB*MIB
plan={'mode':'replace','delete':[{'number':3,'start':p['start'],'size':p['size']}],
      'create':[{'start':s,'size':2*GIB,'role':'esp'},{'start':s+2*GIB,'size':e-s-2*GIB,'role':'root'}]}")
run "$PLAN"
check "the helper finishes" '[ "$RC" = 0 ]'
check "Windows is gone and two partitions take its place" '[ "$(count)" = 5 ] && [ "$(part img3 size)" = "$((2*2097152))" ]'
check "the other partitions are untouched" '[ "$(part img1 size)" = 204800 ] && [ "$(part img4 size)" = "$((900*2048))" ]'

echo "5. Into free space"
windows_drive
sgdisk -d 3 -n 3:117M:+20G -t 3:0700 "$T/disk.img" >/dev/null
PLAN=$(plan "
s=(117+20*1024)*MIB
plan={'mode':'free','create':[{'start':s,'size':GIB,'role':'esp'},{'start':s+GIB,'size':41*GIB,'role':'root'}]}")
run "$PLAN"
check "the helper finishes" '[ "$RC" = 0 ]'
check "nothing existing changed" '[ "$(part img3 size)" = "$((20*2097152))" ] && [ "$(part img1 size)" = 204800 ] && [ "$(count)" = 6 ]'

echo "6. By hand: share the startup partition, take over Windows"
windows_drive
PLAN=$(plan "
e=[x for x in d['parts'] if x['number']==1][0]; p=[x for x in d['parts'] if x['number']==3][0]
ref=lambda x:{'number':x['number'],'start':x['start'],'size':x['size']}
plan={'mode':'manual','esp':ref(e),'esp_format':False,'root':ref(p)}")
run "$PLAN"
check "a 100 MB startup partition is refused as too small" '[ "$RC" != 0 ] && echo "$OUT" | grep -q "too small" && [ "$(part img3 name)" = "Basic data partition" ]'
# The same with a roomier startup partition, as other Linux systems make.
rm -f "$T/disk.img"; truncate -s 64G "$T/disk.img"
sgdisk -a 2048 -n 1:1M:+600M -t 1:ef00 -n 2:0:+40G -t 2:8300 -c 2:"Old Linux" "$T/disk.img" >/dev/null
L=$(losetup --find --show -o $((1<<20)) --sizelimit $((600<<20)) "$T/disk.img"); mkfs.fat -F 32 "$L" >/dev/null; losetup -d "$L"
PLAN=$(plan "
ref=lambda x:{'number':x['number'],'start':x['start'],'size':x['size']}
plan={'mode':'manual','esp':ref(d['parts'][0]),'esp_format':False,'root':ref(d['parts'][1])}")
run "$PLAN"
if [ -z "$ESPFS" ]; then
  check "sharing a startup partition with room works" '[ "$RC" = 0 ] && [ "$(count)" = 2 ]'
  check "the old partition is now marked for DiscoveryOS" 'part img2 name | grep -q "DiscoveryOS"'
else
  check "a startup partition that cannot be read is refused before anything changes" '[ "$RC" != 0 ] && [ "$(part img2 name)" = "Old Linux" ]'
fi
run "$(echo "$PLAN" | sed 's/"esp_format": false/"esp_format": true/')"
check "erasing the startup partition instead works" '[ "$RC" = 0 ] && [ "$(count)" = 2 ]'
check "the old partition is now marked for DiscoveryOS" 'part img2 name | grep -q "DiscoveryOS"'
PLAN=$(plan "
s=(601+40*1024)*MIB
plan={'mode':'manual','delete':[{'number':2,'start':d['parts'][1]['start'],'size':d['parts'][1]['size']}],'esp':{'number':1,'start':d['parts'][0]['start'],'size':d['parts'][0]['size']},'esp_format':True,
      'create':[{'start':601*MIB,'size':30*GIB,'role':'root'},{'start':601*MIB+30*GIB,'size':5*GIB,'role':''}]}")
run "$PLAN"
check "deleting, then creating a system partition and a spare one works" '[ "$RC" = 0 ] && [ "$(count)" = 3 ] && [ "$(part img2 size)" = "$((30*2097152))" ] && [ "$(part img3 size)" = "$((5*2097152))" ]'

echo "7. Erasing the whole drive"
windows_drive
run '{"mode":"erase"}'
check "the helper finishes" '[ "$RC" = 0 ]'
check "two partitions are left" '[ "$(count)" = 2 ] && part img1 type | grep -qi C12A7328'

echo "8. Next to a Windows that is only asleep"
windows_drive
l=$(losetup --find --show -o $((117<<20)) --sizelimit $((62<<30)) "$T/disk.img"); python3 "$(dirname "$0")/ntfs-log.py" "$l" 2.0; losetup -d "$l"
before=$(table)
check "the installer says what to do in Windows" 'probe | grep -q "Fast Startup"'
run "$PLAN_BESIDE"
check "and it is never made smaller" '[ "$RC" != 0 ] && [ "$(table)" = "$before" ]'

echo "9. A drive Windows is only asleep on"
DISCOVERY="${BIN%-installer}"
truncate -s 300M "$T/shared.img"; mkntfs -F -Q -q -L Games "$T/shared.img" >/dev/null 2>&1
how() { "$DISCOVERY" ntfs-check --how "$T/shared.img"; }
check "a new drive is closed" '[ "$(how)" = closed ]'
python3 "$(dirname "$0")/ntfs-log.py" "$T/shared.img" 2.0
check "one Windows still remembers is known" '[ "$(how)" = asleep ]'
# What mount is told: the two programs the helper runs are stand-ins here.
sed -e "s#/usr/bin/discovery#$DISCOVERY#; s#exec /usr/bin/mount#echo#" "$(dirname "$0")/../iso/airootfs/usr/lib/discovery/bin/mount-ntfs3" > "$T/mount-ntfs3"
told() { sh "$T/mount-ntfs3" "$T/shared.img" "/mnt/My Games" "$@" 2>/dev/null; }
check "it is opened to read only" '[ "$(told -n -o rw,uid=1000)" = "-i -t ntfs3 -n -o rw,uid=1000,ro $T/shared.img /mnt/My Games" ]'
check "without options too" '[ "$(told)" = "-i -t ntfs3 -o ro $T/shared.img /mnt/My Games" ]'
python3 "$(dirname "$0")/ntfs-log.py" "$T/shared.img" 1.1
check "once Windows lets go, as ever" '[ "$(told -v -o rw)" = "-i -t ntfs3 -v -o rw $T/shared.img /mnt/My Games" ]'

echo
echo "All $pass checks passed."
