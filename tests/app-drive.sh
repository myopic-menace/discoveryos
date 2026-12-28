#!/usr/bin/env bash
# Rehearses the offline app drive ('discovery app-drive') with the real Flatpak
# and ostree: a small signed app store of its own, one computer that fills a
# drive, others that install from it with the store out of reach. Needs root
# (apps are the system's), Flatpak, ostree and gpg; skipped without them.
# Usage: bash tests/app-drive.sh target/debug/discovery
# shellcheck disable=SC2016,SC2015,SC2034
set -uo pipefail
BIN="$(realpath "${1:-target/debug/discovery}")"
for t in flatpak ostree gpg unshare python3; do command -v "$t" >/dev/null || { echo "  $t not installed, skipped"; exit 0; }; done
[ "$(id -u)" = 0 ] || { echo "  needs root, skipped"; exit 0; }
unshare -n true 2>/dev/null || { echo "  can't cut the network off here, skipped"; exit 0; }
T="$(mktemp -d)"
cleanup() {
    mountpoint -q "$T/small" && umount "$T/small"
    GNUPGHOME="$T/gpg" gpgconf --kill gpg-agent 2>/dev/null
    [ -n "${KEEP:-}" ] || rm -rf "$T"
}
trap cleanup EXIT
pass=0; fail=0
check() { if eval "$2"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $1"; sed 's/^/    | /' "$T/out" | tail -8; fi; }
export LC_ALL=C.UTF-8 DISCOVERY_NO_MOUNT=1 XDG_DATA_HOME="$T/home" XDG_CACHE_HOME="$T/cache"
ARCH="$(uname -m)"; COLL=org.flathub.Stable; HUB="$T/hub"

# ---- a signed store
mkdir -p "$T/gpg" "$T/home"; chmod 700 "$T/gpg"
GNUPGHOME="$T/gpg" gpg --batch --quiet --passphrase '' --quick-gen-key 'Test store <store@example.org>' ed25519 sign never 2>/dev/null
KEY="$(GNUPGHOME="$T/gpg" gpg --list-keys --with-colons 2>/dev/null | awk -F: '/^fpr/{print $10; exit}')"
GNUPGHOME="$T/gpg" gpg --export "$KEY" > "$T/key.gpg"
SIGN=("--gpg-sign=$KEY" "--gpg-homedir=$T/gpg")
# Any set-up of our own runs Flatpak in a folder of its own too.
export FLATPAK_SYSTEM_DIR="$T/none"
publish() { flatpak build-export "${SIGN[@]}" --collection-id=$COLL "$@" >/dev/null 2>&1; }
listed() { flatpak build-update-repo "${SIGN[@]}" "$HUB" >/dev/null 2>&1; }
runtime() { # ID BRANCH MORE
    local d="$T/build/$1"
    mkdir -p "$d/files/share"; head -c 700000 /dev/urandom > "$d/files/share/data"
    printf '[Runtime]\nname=%s\nruntime=%s/%s/%s\nsdk=%s/%s/%s\n%b' "$1" "$1" "$ARCH" "$2" "$1" "$ARCH" "$2" "${3:-}" > "$d/metadata"
    publish --runtime --files=files "$HUB" "$d" "$2"
}
app() { # ID RUNTIME BRANCH MORE KB
    local d="$T/build/$1"
    mkdir -p "$d/files/bin" "$d/export/share/applications"
    printf '#!/bin/sh\necho hello\n' > "$d/files/bin/x"; chmod +x "$d/files/bin/x"
    head -c "${5:-600}000" /dev/urandom > "$d/files/data"
    printf '[Desktop Entry]\nType=Application\nName=The %s\nExec=x\n' "${1##*.}" > "$d/export/share/applications/$1.desktop"
    printf '[Application]\nname=%s\nruntime=%s/%s/%s\nsdk=%s/%s/%s\ncommand=x\n%b' "$1" "$2" "$ARCH" "$3" "$2" "$ARCH" "$3" "${4:-}" > "$d/metadata"
    publish "$HUB" "$d" stable
}
runtime org.test.Platform 23 '\n[Extension org.test.Platform.GL]\nversions=23;1.4\nversion=1.4\ndirectory=lib/GL\nsubdirectories=true\nno-autodownload=true\ndownload-if=active-gl-driver\n\n[Extension org.test.Platform.Locale]\ndirectory=share/runtime/locale\nautodelete=true\nlocale-subset=true\n'
runtime org.test.Platform.GL.default 23 "\n[ExtensionOf]\nref=runtime/org.test.Platform/$ARCH/23\n"
L="$T/build/org.test.Platform.Locale"; mkdir -p "$L"/files/{en,de}; echo en > "$L/files/en/x"; echo de > "$L/files/de/x"
printf '[Runtime]\nname=org.test.Platform.Locale\n\n[ExtensionOf]\nref=runtime/org.test.Platform/%s/23\n' "$ARCH" > "$L/metadata"
publish --runtime --files=files "$HUB" "$L" 23
runtime org.test.Other 1
app org.test.One org.test.Platform 23
app org.test.Two org.test.Platform 23
app org.test.Three org.test.Other 1
echo hello > "$T/extra.bin"
app org.test.Extra org.test.Platform 23 "\n[Extra Data]\nname=x\nchecksum=$(sha256sum "$T/extra.bin" | cut -d' ' -f1)\nsize=6\nuri=http://127.0.0.1:9/extra.bin\n"
listed

# ---- computers: each has an app store and folders of its own
use() { export FLATPAK_SYSTEM_DIR="$T/$1/flatpak" DISCOVERY_STATE="$T/$1/state" DISCOVERY_RUN="$T/$1/run" DISCOVERY_LOGDIR="$T/$1/log"; }
computer() { use "$1"; mkdir -p "$T/$1"/{state,run,log}; flatpak remote-add --system --gpg-import="$T/key.gpg" flathub "file://$HUB" 2>/dev/null; }
online() { [ -d "$HUB" ] || mv "$HUB.away" "$HUB"; }
offline() { [ -d "$HUB.away" ] || mv "$HUB" "$HUB.away"; }
drive() { "$BIN" app-drive --at "$1" "${@:2}" > "$T/out" 2>&1 < /dev/null; }
have() { grep -qx "$1" <(flatpak list --system -a --columns=application 2>/dev/null); }
commit() { flatpak info --system --show-commit "$1" 2>/dev/null; }
onit() { (cd "$1/.ostree/repo/refs/mirrors/$COLL" && find . -type f) 2>/dev/null | sed 's|^\./||' | sort; }
sound() { ostree fsck --repo="$1/.ostree/repo" >/dev/null 2>&1; }

echo "1. A drive is filled"
computer maker
flatpak install --system --noninteractive flathub org.test.One org.test.Two org.test.Three >/dev/null 2>&1
cp "$FLATPAK_SYSTEM_DIR/repo/config" "$T/config.before"
S="$T/stick"; mkdir -p "$S/Photos"; echo mine > "$S/Photos/one"; echo note > "$S/note.txt"
drive "$S" size
check "the size comes first" 'grep -q "About .* to copy" "$T/out" && [ ! -e "$S/.ostree" ]'
offline
drive "$S" add org.test.One org.test.Three; rc=$?
check "two apps are copied, with the store out of reach" '[ $rc = 0 ] && [ "$(onit "$S" | grep -c ^app/)" = 2 ]'
check "with their runtimes, driver and languages" '[ "$(onit "$S" | grep -cE "^runtime/org\.test\.(Platform|Other|Platform\.GL\.default|Platform\.Locale)/")" = 4 ]'
check "nothing in the maker's own settings changed" 'cmp -s "$FLATPAK_SYSTEM_DIR/repo/config" "$T/config.before"'
check "other files on the drive are as they were" '[ "$(cat "$S/Photos/one" "$S/note.txt")" = "$(printf "mine\nnote")" ] && [ "$(find "$S" -mindepth 1 -maxdepth 1 | wc -l)" = 3 ]'
drive "$S" list
check "the list has their names" 'grep -q "The One" "$T/out" && grep -q "2 apps" "$T/out"'
drive "$S" add org.test.Two
check "what is on it is sound" 'sound "$S"'

echo "2. An app that fetches itself can't go on a drive"
online
drive "$S" add org.test.Extra; rc=$?
check "it is said, and the rest is untouched" '[ $rc != 0 ] && grep -q "without the internet" "$T/out" && ! onit "$S" | grep -c >/dev/null Extra && sound "$S"'

echo "3. An app this computer does not have is fetched for the drive only"
computer empty
S2="$T/stick2"; mkdir "$S2"
drive "$S2" add org.test.One; rc=$?
check "it is on the drive" '[ $rc = 0 ] && onit "$S2" | grep -c >/dev/null "^app/org.test.One/" && sound "$S2"'
check "and not on the computer" '! have org.test.One && [ -z "$(ls "$DISCOVERY_STATE")" ]'
offline
drive "$S2" add org.test.Three; rc=$?
check "offline that is said" '[ $rc != 0 ] && grep -q "could not be downloaded" "$T/out" && onit "$S2" | grep -c >/dev/null "^app/org.test.One/"'

echo "4. Another computer installs from it, offline"
computer other
drive "$S" install org.test.One org.test.Three; rc=$?
check "both apps are installed" '[ $rc = 0 ] && have org.test.One && have org.test.Three'
check "with what they run on" 'have org.test.Platform && have org.test.Other && have org.test.Platform.GL.default'
check "nothing is left behind" '[ -z "$(ls "$DISCOVERY_STATE")" ]'
check "the store's signature is still asked for" '! grep -q "gpg-verify=false" "$FLATPAK_SYSTEM_DIR/repo/config"'
drive "$S" install org.test.Absent; rc=$?
check "an app that is not on it is said" '[ $rc != 0 ] && grep -q "not on the drive" "$T/out"'

echo "5. A changed drive is refused"
computer careful
for how in swapped signature other; do
    B="$T/bad-$how"; cp -a "$S" "$B"; O="$B/.ostree/repo/objects"; M="$B/.ostree/repo/refs/mirrors/$COLL"
    C="$(cat "$M/app/org.test.One/$ARCH/stable")"
    case $how in
        swapped) # another file under the name of the app's own
            find "$O" -name '*.filez' -size +300k | while read -r f; do printf XXXX | dd of="$f" bs=1 seek=4000 conv=notrunc 2>/dev/null; done ;;
        signature) # a version nobody signed, with the signature of a real one
            mkdir -p "$T/evil"; ostree --repo="$T/evil" init --mode=archive
            cp -a "$T/build/org.test.One" "$T/evil-tree"; echo changed > "$T/evil-tree/files/bin/x"
            E="$(ostree --repo="$B/.ostree/repo" commit --orphan --no-bindings -s x --tree=dir="$T/evil-tree" --add-metadata-string="ostree.collection-binding=$COLL" 2>/dev/null)"
            cp "$O/${C:0:2}/${C:2}.commitmeta" "$O/${E:0:2}/${E:2}.commitmeta"; echo "$E" > "$M/app/org.test.One/$ARCH/stable" ;;
        other) cp "$M/app/org.test.Two/$ARCH/stable" "$M/app/org.test.One/$ARCH/stable" ;;
    esac
    ostree --repo="$B/.ostree/repo" summary -u >/dev/null 2>&1
    drive "$B" install org.test.One; rc=$?
    check "$how: nothing is installed, and it is said" '[ $rc != 0 ] && ! have org.test.One && grep -q "damaged or were changed" "$T/out" && [ -z "$(ls "$DISCOVERY_STATE")" ]'
done
mkdir -p "$T/linked/.ostree/repo" "$T/keepme"; echo x > "$T/keepme/file"; ostree --repo="$T/linked/.ostree/repo" init --mode=archive
rm -rf "$T/linked/.ostree/repo/tmp"; ln -s "$T/keepme" "$T/linked/.ostree/repo/tmp"
use maker; drive "$T/linked" add org.test.One; rc=$?
check "a drive whose folders point elsewhere is left alone" '[ $rc != 0 ] && [ -f "$T/keepme/file" ]'

echo "6. Taking one off keeps what another needs"
drive "$S" remove "The One"; rc=$?
check "it is gone, its runtime is not" '[ $rc = 0 ] && ! onit "$S" | grep -c >/dev/null org.test.One && onit "$S" | grep -c >/dev/null "^runtime/org.test.Platform/" && sound "$S"'
drive "$S" remove org.test.Three
check "a runtime nothing needs goes with it" '! onit "$S" | grep -c >/dev/null org.test.Other && sound "$S"'
computer third
drive "$S" install org.test.Two; rc=$?
check "the other still installs" '[ $rc = 0 ] && have org.test.Two'

echo "7. Refresh, and an update from the drive"
use maker; drive "$S" add org.test.One
online; app org.test.One org.test.Platform 23 '' 700; listed
use maker; old="$(commit org.test.One)"; before="$(cat "$S/.ostree/repo/refs/mirrors/$COLL/app/org.test.One/$ARCH/stable")"
offline; drive "$S" refresh; rc=$?
check "offline it says so and changes nothing" '[ $rc != 0 ] && grep -q "could not be reached" "$T/out" && [ "$(cat "$S/.ostree/repo/refs/mirrors/$COLL/app/org.test.One/$ARCH/stable")" = "$before" ]'
online; drive "$S" refresh; rc=$?
now="$(cat "$S/.ostree/repo/refs/mirrors/$COLL/app/org.test.One/$ARCH/stable")"
check "online the newer version is on it" '[ $rc = 0 ] && [ "$now" != "$before" ] && [ "$now" = "$(commit org.test.One)" ] && [ "$old" != "$now" ] && sound "$S"'
use other; was="$(commit org.test.One)"
offline; drive "$S" install org.test.One; rc=$?
check "another computer is brought up to date from it" '[ $rc = 0 ] && [ "$was" != "$now" ] && [ "$(commit org.test.One)" = "$now" ]'
online; computer nobody; drive "$S2" refresh; rc=$?
check "one that is on no computer is fetched anew" '[ $rc = 0 ] && [ "$(cat "$S2/.ostree/repo/refs/mirrors/$COLL/app/org.test.One/$ARCH/stable")" = "$now" ]'

echo "8. Apps picked while installing come from a drive that is plugged in"
mkdir -p "$T/bin"
for p in systemctl loginctl systemd-run busctl runuser; do printf '#!/bin/sh\nexit 0\n' > "$T/bin/$p"; done
printf '#!/bin/sh\necho full\n' > "$T/bin/nmcli"
printf '#!/bin/sh\n[ ! -e "%s" ]\n' "$T/cut" > "$T/bin/curl"
chmod +x "$T/bin"/*
drive "$S" remove org.test.Two
computer new
jobs() { printf '{"user":"","jobs":[{"id":"t/one","name":"One","flatpak":["org.test.One"]},{"id":"t/two","name":"Two","flatpak":["org.test.Two"]}]}' > "$DISCOVERY_STATE/setup-queue.json"; }
setup() { PATH="$T/bin:$PATH" DISCOVERY_TEST_DRIVE="$1" DISCOVERY_TEST_NO_PAUSE=1 DISCOVERY_TOP="$T/top" DISCOVERY_ESP="$T/esp" "$BIN" apps --run > "$T/out" 2>&1 < /dev/null; }
isdone() { python3 -I -c 'import json,sys; sys.exit(not [j for j in json.load(open(sys.argv[1]))["jobs"] if j["id"]==sys.argv[2]][0].get("done"))' "$DISCOVERY_STATE/setup-queue.json" "$1"; }
jobs; offline; touch "$T/cut"; setup "$S"
check "offline, what is on the drive is set up" 'have org.test.One && isdone t/one'
check "and the rest waits without using up a try" '! have org.test.Two && ! isdone t/two && ! grep -q "\"attempts\": *[1-9]" "$DISCOVERY_STATE/setup-queue.json"'
online; rm "$T/cut"; setup "$S"
check "online the rest comes from the store" 'have org.test.Two && isdone t/two'
computer newer; jobs; setup "$T/bad-swapped"
check "a changed drive is passed over for the store" 'have org.test.One && isdone t/one && isdone t/two && grep -q "not installed from the drive" "$DISCOVERY_LOGDIR"/*'

echo "9. Too small a drive, and stopping halfway"
app org.test.Big org.test.Platform 23 '' 200000; listed
use maker; flatpak install --system --noninteractive flathub org.test.Big >/dev/null 2>&1
truncate -s 260M "$T/small.img"
if mkfs.ext4 -q "$T/small.img" 2>/dev/null && mkdir -p "$T/small" && mount -o loop "$T/small.img" "$T/small" 2>/dev/null; then
    drive "$T/small" add org.test.One org.test.Big; rc=$?
    check "what fits is on it, what does not is named" 'onit "$T/small" | grep -c >/dev/null org.test.One && ! onit "$T/small" | grep -c >/dev/null org.test.Big && grep -q "has room for" "$T/out" && sound "$T/small"'
else
    echo "  can't mount a scratch drive here, that part skipped"
fi
B="$T/stopped"; mkdir "$B"; drive "$B" add org.test.One
python3 -I - "$BIN" "$B" > "$T/out" 2>&1 <<'P'
import os, signal, subprocess, sys, time
def size(): return sum(os.path.getsize(os.path.join(d, f)) for d, _, n in os.walk(sys.argv[2]) for f in n if os.path.exists(os.path.join(d, f)))
start = size()
p = subprocess.Popen([sys.argv[1], "app-drive", "--at", sys.argv[2], "add", "org.test.Big"], start_new_session=True, stdin=subprocess.DEVNULL)
while p.poll() is None and size() < start + 20_000_000:
    time.sleep(0.01)
if p.poll() is None:
    os.killpg(p.pid, signal.SIGHUP)
p.wait()
P
check "stopped: it says so, and what was there works" 'grep -q "Stopped" "$T/out" && onit "$B" | grep -c >/dev/null org.test.One && ! onit "$B" | grep -c >/dev/null org.test.Big && sound "$B" && [ "$(du -sm "$B" | cut -f1)" -lt 20 ]'
drive "$B" add org.test.Big; rc=$?
check "and it can be finished later" '[ $rc = 0 ] && onit "$B" | grep -c >/dev/null org.test.Big && sound "$B"'

echo "$pass checks passed, $fail failed"
[ "$fail" = 0 ]
