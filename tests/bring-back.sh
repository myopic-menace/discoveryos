#!/usr/bin/env bash
# Brings a computer back from a backup, with the real programs: a backup is
# made by 'discovery backup now' on scratch drives, spoiled the way a stranger
# could, and brought into a new home. Needs root and loop devices. It runs in
# mounts of its own: the /home, /etc and /dev of this computer are not used.
# Usage: bash tests/bring-back.sh target/debug/discovery target/debug/discovery-installer
# shellcheck disable=SC2016,SC2015,SC2034,SC2317,SC2329
set -uo pipefail
if [ -z "${BB_INSIDE:-}" ]; then
    BIN="$(realpath "${1:-target/debug/discovery}")"; INST="$(realpath "${2:-target/debug/discovery-installer}")"
    for t in rsync mkfs.ext4 setpriv unshare losetup python3; do command -v "$t" >/dev/null || { echo "  $t not installed, skipped"; exit 0; }; done
    [ "$(id -u)" = 0 ] || { echo "  needs root, skipped"; exit 0; }
    T="$(mktemp -d /tmp/discovery-bring-back.XXXXXX)"
    LOOPS=()
    cleanup() { for d in "${LOOPS[@]}"; do losetup -d "$d" 2>/dev/null; done; rm -rf "$T"; }
    trap cleanup EXIT
    drive() { # NAME MAKER...
        local n="$1"; shift
        truncate -s 3G "$T/$n.img"; "$@" "$T/$n.img" >/dev/null 2>&1 || return 1
        LOOPS+=("$(losetup --find --show "$T/$n.img")"); echo "${LOOPS[-1]}" > "$T/$n.dev"
    }
    drive linux mkfs.ext4 -q -L "Blue drive" || { echo "  no loop devices here, skipped"; exit 0; }
    # A drive that knows no owners: exFAT, else FAT32, else (a kernel with
    # neither) a Linux one set up by hand in the same one-folder layout.
    if grep -qw exfat /proc/filesystems && command -v mkfs.exfat >/dev/null; then drive stick mkfs.exfat -L Stick; echo exfat > "$T/stick.kind"
    elif grep -qw vfat /proc/filesystems && command -v mkfs.vfat >/dev/null; then drive stick mkfs.vfat -F 32 -n STICK; echo vfat > "$T/stick.kind"
    else drive stick mkfs.ext4 -q -L Stick; echo made > "$T/stick.kind"; fi
    BB_INSIDE=1 T="$T" BIN="$BIN" INST="$INST" unshare -m --propagation private bash "$0"
    exit $?
fi

pass=0; fail=0
check() { if eval "$2"; then pass=$((pass + 1)); echo "  ok   $1"; else fail=$((fail + 1)); echo "  FAILED: $1"; tail -8 "$T/out" | tr '\r' '\n' | tail -8 | sed 's/^/    | /'; fi; }
export LC_ALL=C.UTF-8
# ---- a computer of its own: homes, accounts, and drives by their names
mkdir -p "$T"/{home,etc,run,dev,m}
cat > "$T/passwd" <<'P'
root:x:0:0::/root:/bin/bash
al:x:4001:4001:Al Sample,,,:/home/al:/bin/bash
bea:x:4002:4002:Bea Sample:/home/bea:/bin/bash
P
# The programs may themselves be somewhere under /home.
touch "$T/discovery" "$T/installer"; mount --bind "$BIN" "$T/discovery"; mount --bind "$INST" "$T/installer"; BIN="$T/discovery"; INST="$T/installer"; cd /
mount --bind "$T/home" /home; mount --bind "$T/passwd" /etc/passwd
# What a new account starts with, whatever this computer keeps there (GitHub's: several hundred megabytes).
mkdir -p "$T/skel/.config"; for f in .bashrc .bash_profile .config/started; do echo "as every new account" > "$T/skel/$f"; done
mkdir -p /etc/skel; mount --bind "$T/skel" /etc/skel
mkdir -p /run/discovery; mount --bind "$T/run" /run/discovery
mount -t tmpfs tmpfs "$T/dev"; mkdir "$T/dev/u" "$T/dev/w"
mount -t overlay overlay -o "lowerdir=/dev,upperdir=$T/dev/u,workdir=$T/dev/w" /dev
mkdir -p /dev/disk/by-uuid
LINUX="$(cat "$T/linux.dev")"; STICK="$(cat "$T/stick.dev")"
LU="$(blkid -p -s UUID -o value "$LINUX")"; SU="$(blkid -p -s UUID -o value "$STICK")"
plug() { ln -sf "$1" "/dev/disk/by-uuid/$2"; }
pull() { rm -f "/dev/disk/by-uuid/$1"; }
plug "$LINUX" "$LU"; plug "$STICK" "$SU"
computer() { # each computer keeps its own records
    export DISCOVERY_STATE="$T/$1/state" DISCOVERY_LOGDIR="$T/$1/log" DISCOVERY_RUN="$T/$1/run" DISCOVERY_TOP="$T/$1/top" DISCOVERY_ESP="$T/$1/efi"
    mkdir -p "$DISCOVERY_STATE" "$DISCOVERY_LOGDIR" "$DISCOVERY_RUN"
}
put() { mkdir -p "$(dirname "$1")"; printf '%s' "$2" > "$1"; }
backup() { "$BIN" backup now < /dev/null > "$T/out" 2>&1; }
choose() { printf '{"uuid":"%s","label":"%s"}' "$1" "$2" > "$DISCOVERY_STATE/backup.json"; }
back() { "$BIN" backup bring-back < /dev/null > "$T/out" 2>&1; }
person() { # NAME UID
    rm -rf "/home/${1:?}"; mkdir -p "/home/$1"; cp -a /etc/skel/. "/home/$1/"; chown -R "$2:$2" "/home/$1"; chmod 700 "/home/$1"
}
# What the installer writes down. (tests/install.sh goes through the installer.)
job() { # UUID SNAPSHOT PERSON USER
    printf '{"uuid":"%s","drive":"Blue drive","id":"%s","computer":"%s","snapshot":"%s","person":"%s","user":"%s","started":%s}' "$1" "$ID" "$COMPUTER" "$2" "$3" "$4" "$(date +%s)" > "$DISCOVERY_STATE/bring-back.json"
}
stamps() { find "$D/$COMPUTER" -maxdepth 1 -name '[0-9]*_*' -printf '%f\n' | sort; }
sum() { (cd "$1" && find . -printf '%P %y %m %U %s %T@ %l\n' | sort | md5sum); }

echo "1. A backup made by the real program"
computer old
person al 4001; person bea 4002
put /home/al/Documents/letter.txt "dear"; put /home/al/Pictures/lake.jpg "jpg"; put "/home/al/Videos/a film.mp4" "$(head -c 300000 /dev/zero | tr '\0' v)"
put /home/al/.config/app/set "1"; put /home/al/.ssh/id_ed25519 "key"; chmod 700 /home/al/.ssh; chmod 600 /home/al/.ssh/id_ed25519
put /home/al/.cache/junk x
W=.config/cosmic/com.system76.CosmicBackground/v1/all
put "/home/al/$W" '(output: "all", source: Path("/home/al/Pictures/lake.jpg"), filter_by_theme: false)'
put /home/al/.config/discovery/mouse.conf "$(printf 'side-back=copy\n')"
put /home/al/.config/discovery/backup.json '{"everything":true,"folders":[]}'
put /home/al/.config/cosmic/com.system76.CosmicComp/v1/xkb_config 'old keyboard'
put /home/bea/Documents/list.txt "milk"; put /home/bea/Music/song.ogg "la"; put /home/bea/Secret/diary "x"
put "/home/bea/Wallpapers/hill.jpg" "jpg"; put "/home/bea/$W" '(output: "all", source: Path("/home/bea/Wallpapers/hill.jpg"))'
put /home/bea/.config/discovery/claude.key "sk-secret"
chown -R 4001:4001 /home/al; chown -R 4002:4002 /home/bea
choose "$LU" "Blue drive"
backup; check "the first backup works" '[ $? = 0 ] && grep -q "Done" "$T/out"'
mkdir -p "$T/look"; mount "$LINUX" "$T/look"
D="$T/look/Discovery backup"; COMPUTER="$(ls "$D")"; 
STAMP=2026-01-05_0900   # some time ago: two backups in one minute would be one
mv "$D/$COMPUTER/$(stamps | tail -1)" "$D/$COMPUTER/$STAMP"; ln -sfn "$STAMP" "$D/$COMPUTER/latest"
B="$D/$COMPUTER/$STAMP"
ID="$(grep -oE '[0-9a-f]{32}' "$D/$COMPUTER/about-this-computer.json" | head -1)"
check "the description is beside the files" 'python3 -c "
import json,sys
a=json.load(open(sys.argv[1])); assert a[\"version\"]==1 and len(a[\"id\"])==32
p=a[\"people\"]; assert p[\"al\"][\"name\"]==\"Al Sample\" and sorted(p)==[\"al\",\"bea\"], p
assert sys.argv[2] in p[\"bea\"][\"settings\"]" "$D/$COMPUTER/about-this-computer.json" "$W"'
check "no key or password is in it" '! grep -qE "sk-secret|\"key\"|xkb" "$D/$COMPUTER/about-this-computer.json"'
check "with only some folders chosen, the wallpaper comes along and nothing else does" '[ -f "$B/bea/Wallpapers/hill.jpg" ] && [ ! -e "$B/bea/Secret" ]'

echo "2. What a stranger could leave on the drive"
E="$B/al"; mkdir -p "$T/outside"; chown 4001:4001 "$T/outside"
ln -s /etc/shadow "$E/Documents/shadow"; ln -s "$T/outside" "$E/Outside"; mkfifo "$E/Documents/pipe"; mknod "$E/Documents/null" c 1 3
put "$E/Documents/setuid" x; chmod 6777 "$E/Documents/setuid"
put "$E/Documents/odd-owner" x; chown 12345:54321 "$E/Documents/odd-owner"; chmod 000 "$E/Documents/odd-owner"
put "$E/Documents/both.txt" "backup"
ln -s "$COMPUTER" "$D/linked"; ln -s al "$B/zed"; mkdir -p "$D/.hidden/$STAMP/al" "$D/a b/$STAMP/al"
python3 - "$D/$COMPUTER/about-this-computer.json" <<'P'
import json,sys
a=json.load(open(sys.argv[1])); s=a["people"]["al"]["settings"]
s["../../../../tmp/owned"]="x"; s[".bashrc"]="evil"; s[".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom"]="Spawn(evil)"
a["packages"]=["--root=/","htop"]; a["other_apps"]=[["../x","X"],["org.kde.krita","Krita"]]
json.dump(a,open(sys.argv[1],"w"))
P
BEFORE="$(sum "$D")"; umount "$T/look"
"$INST" --restore find > "$T/found" 2>"$T/out"
check "the installer finds the people, and only real folders" 'python3 -c "
import json,sys
s=json.load(open(sys.argv[1]))[\"ok\"]; p=[(x[\"computer\"],x[\"person\"],x[\"name\"]) for d in s for x in d[\"people\"]]
assert sorted(x[1:] for x in map(tuple,p))==[(\"al\",\"Al Sample\"),(\"bea\",\"Bea Sample\")], p
al=[x for d in s for x in d[\"people\"] if x[\"person\"]==\"al\"][0]
assert al[\"packages\"]==[\"htop\"] and al[\"other_apps\"]==[[\"org.kde.krita\",\"Krita\"]] and al[\"look\"] and al[\"mouse\"], al
assert s[0][\"disk\"]==sys.argv[2], s" "$T/found" "$LINUX"'
check "nothing is left open afterwards" '! grep -q run/bring-back /proc/mounts'

echo "3. Into a new account with another name, cut short and carried on"
computer new
mkdir "$T/oldhome"; mv /home/al /home/bea "$T/oldhome/"
printf 'root:x:0:0::/root:/bin/bash\nrobin:x:4001:4001:Robin:/home/robin:/bin/bash\n' > /etc/passwd
person robin 4001
put /home/robin/Documents/both.txt "newer"; put /home/robin/.config/cosmic/com.system76.CosmicComp/v1/xkb_config "new keyboard"
chown -hR 4001:4001 /home/robin
job "$LU" "$STAMP" al robin
pull "$LU"; back
check "without the drive it says to plug it in" 'grep -q "Plug it in" "$T/out" && [ -f "$DISCOVERY_STATE/bring-back.json" ]'
plug "$LINUX" "$LU"
# Killed (a power cut) as soon as the first pieces are written down.
"$BIN" backup bring-back < /dev/null > "$T/out" 2>&1 & P=$!
for _ in $(seq 400); do grep -q '"done": \[$' "$DISCOVERY_STATE/bring-back.json" 2>/dev/null && break; sleep 0.01; done
kill -9 "$P" 2>/dev/null; wait "$P" 2>/dev/null; pkill -9 -P "$P" 2>/dev/null
check "after a power cut the rest is still written down" '[ -f "$DISCOVERY_STATE/bring-back.json" ]'
umount /run/discovery/bring-back/* 2>/dev/null
choose "$LU" "Blue drive"
"$BIN" backup --auto > "$T/out" 2>&1
check "no backup is made over it meanwhile" '[ ! -e "$DISCOVERY_STATE/backup-id" ]'
back; check "it carries on to the end" 'grep -q "Your files are back" "$T/out" && [ ! -e "$DISCOVERY_STATE/bring-back.json" ] && [ -f "$DISCOVERY_STATE/brought-back.json" ]'
H=/home/robin
check "files, settings and keys are there, and belong to the new account" '[ "$(cat $H/Documents/letter.txt)" = dear ] && [ -s "$H/Videos/a film.mp4" ] && [ "$(cat $H/.config/app/set)" = 1 ] && [ "$(stat -c "%a %U" $H/.ssh/id_ed25519)" = "600 robin" ] && [ -z "$(find $H ! -uid 4001 -o ! -gid 4001)" ]'
check "the home folder stays private" '[ "$(stat -c %a $H)" = 700 ]'
check "what was there already is not replaced" '[ "$(cat $H/Documents/both.txt)" = newer ] && [ "$(cat $H/.config/cosmic/com.system76.CosmicComp/v1/xkb_config)" = "new keyboard" ] && [ ! -e $H/.cache/junk ]'
check "the wallpaper has its new place" 'grep -q "/home/robin/Pictures/lake.jpg" "$H/$W" && [ -f $H/Pictures/lake.jpg ]'
check "mouse buttons are back" '[ -s "$H/.config/discovery/mouse.conf" ]'
check "links stay links, devices and pipes stay behind" '[ -L $H/Documents/shadow ] && [ -L $H/Outside ] && [ ! -e $H/Documents/pipe ] && [ ! -e $H/Documents/null ]'
check "no set-user marks, nothing others may write" '[ -z "$(find $H -perm /7022 ! -type l)" ]'
check "a file with a strange owner and no permissions is readable now" '[ -r $H/Documents/odd-owner ] && [ "$(stat -c %a $H/Documents/odd-owner)" = 400 ]'
check "nothing was written outside the home folder" '[ -z "$(ls -A "$T/outside")" ] && [ ! -e /tmp/owned ] && ! grep -q evil $H/.bashrc && [ ! -e $H/.config/cosmic/com.system76.CosmicSettings.Shortcuts ]'
mount -o ro "$LINUX" "$T/look"
check "the backup itself did not change" '[ "$(sum "$D")" = "$BEFORE" ]'
umount "$T/look"

echo "4. The first backup of the new computer"
backup; check "it works" 'grep -q "Done" "$T/out"'
mount "$LINUX" "$T/look"
rm -f "$D/linked"; rm -rf "${D:?}/.hidden" "${D:?}/a b"
check "it goes into the same folder and the old one stays" '[ "$(ls "$D")" = "$COMPUTER" ] && [ "$(stamps | wc -l)" = 2 ]'
N="$D/$COMPUTER/$(stamps | tail -1)"
check "the new name is used, and nothing is stored twice" '[ -f "$N/robin/Documents/letter.txt" ] && [ ! -e "$N/al" ] && [ "$(stat -c %h "$N/robin/Videos/a film.mp4")" -ge 2 ]'
check "bea, who is not on this computer, keeps her backup" 'ls -d "$D/$COMPUTER"/*/bea >/dev/null'
umount "$T/look"

echo "5. A drive with one folder, as on exFAT ($(cat "$T/stick.kind"))"
if [ "$(cat "$T/stick.kind")" = made ]; then
    mount "$STICK" "$T/look"; mkdir -p "$T/look/Discovery backup/$COMPUTER/latest"; cp -R "$T/oldhome/bea" "$T/look/Discovery backup/$COMPUTER/latest/bea"; chmod -R 777 "$T/look"; umount "$T/look"
else
    computer old2; mv "$T/oldhome/bea" /home/bea; choose "$SU" Stick; backup; check "a backup onto it works" 'grep -q "Done" "$T/out"'; mv /home/bea "$T/oldhome/bea"
fi
computer new2; person robin 4001; ln -s "$T/outside" /home/robin/Music; chown -h 4001:4001 /home/robin/Music; job "$SU" latest bea robin; back
check "it comes back" '[ "$(cat $H/Documents/list.txt)" = milk ] && [ -z "$(find $H ! -uid 4001)" ]'
check "a link in the way is not written through, and it says so" '[ -z "$(ls -A "$T/outside")" ] && grep -q "Music" "$T/out"'
check "with usual permissions, whatever the drive says" '[ "$(stat -c %a $H/Documents/list.txt)" = 644 ] && [ -z "$(find $H -perm /7022 ! -type l)" ]'

echo "6. No room"
computer new3; mkdir -p "$T/m"; mount -t tmpfs -o size=60m tmpfs /home; person robin 4001
mount "$LINUX" "$T/look"; S2="$(stamps | tail -1)"; head -c 80000000 /dev/zero > "$D/$COMPUTER/$S2/robin/Videos/big.mp4"; umount "$T/look"
job "$LU" "$S2" robin robin; back
check "what does not fit is named and the rest is there" 'grep -q "no room for Videos" "$T/out" && [ "$(cat $H/Documents/letter.txt)" = dear ] && [ ! -e $H/Videos ]'
backup; mount -o ro "$LINUX" "$T/look"
check "and the backup that holds it is kept" '[ -f "$D/$COMPUTER/$S2/robin/Videos/big.mp4" ]'
umount "$T/look"; umount /home

echo
[ "$fail" = 0 ] && echo "bring-back: all $pass checks passed" || { echo "bring-back: $fail of $((pass + fail)) checks failed"; exit 1; }
