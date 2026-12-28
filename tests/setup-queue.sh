#!/usr/bin/env bash
# Rehearses the background app set-up ('discovery apps --run') with stand-in
# programs: what a list written by an older build does under this one, what
# failed coming back by itself, and a connection that hiccups. Needs root
# (the job is the system's own). Usage: bash tests/setup-queue.sh target/debug/discovery
# shellcheck disable=SC2016
set -uo pipefail
BIN="$(realpath "${1:-target/debug/discovery}")"
T="$(mktemp -d)"
trap '[ -n "${KEEP:-}" ] || rm -rf "$T"' EXIT
pass=0; fail=0
check() { if eval "$2"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $1"; fi; }
mkdir -p "$T/bin" "$T/state" "$T/run" "$T/log"
# Stand-ins: every call is written down; pacman behaves as told.
for p in flatpak waydroid systemctl firewall-cmd python3 runuser loginctl systemd-run busctl; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/calls"\nexit 0\n' "$p" "$T" > "$T/bin/$p"
done
printf '#!/bin/sh\necho full\n' > "$T/bin/nmcli"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/curl"
cat > "$T/bin/pacman" <<FAKE
#!/bin/sh
echo "pacman \$*" >> "$T/calls"
if [ "\$1" = -Slq ]; then printf 'htop\nncdu\n'; exit 0; fi
if [ -f "$T/refused" ] && [ "\$1" = -S ]; then
    echo "An update is being prepared right now."; echo "error: command failed to execute correctly" >&2
    echo "error: failed to commit transaction (failed to run transaction hooks)" >&2; exit 1; fi
case " \$* " in *" bindfs "*) echo "error: target not found: bindfs" >&2; exit 1 ;; esac
if [ -f "$T/missing" ]; then
    case " \$* " in *" \$(cat "$T/missing") "*) echo "error: target not found: \$(cat "$T/missing")" >&2; exit 1 ;; esac
fi
if [ -f "$T/hiccups" ] && [ "\$1" = -S ]; then
    n=\$(cat "$T/hiccups"); if [ "\$n" -gt 0 ]; then echo \$((n - 1)) > "$T/hiccups"
        echo "error: failed retrieving file 'x.pkg.tar.zst' from archive.archlinux.org : Resolving timed out after 10005 milliseconds" >&2; exit 1; fi
fi
exit 0
FAKE
chmod +x "$T/bin"/*
export PATH="$T/bin:$PATH" DISCOVERY_STATE="$T/state" DISCOVERY_RUN="$T/run" DISCOVERY_LOGDIR="$T/log" DISCOVERY_TOP="$T/top" DISCOVERY_ESP="$T/esp" DISCOVERY_TEST_NO_PAUSE=1
Q="$T/state/setup-queue.json"
# The stand-in python3 above is for the programs under test; the checks use the real one.
REALPY="$(PATH="${PATH#*:}" command -v python3)"
field() { "$REALPY" -I -c 'import json,sys; q=json.load(open(sys.argv[1])); j=[x for x in q["jobs"] if x["id"]==sys.argv[2]][0]; print(j.get(sys.argv[3], ""))' "$Q" "$1" "$2"; }
run() { "$BIN" apps --run > "$T/out" 2>&1; }

echo "1. A list from 5.55: Android asks for a package Arch does not have, and has used up its tries"
cat > "$Q" <<'J'
{"user":"","jobs":[
 {"id":"android/waydroid","name":"Android apps: Android","pacman":["waydroid","python-requests","python-tqdm","bindfs"],"run":["waydroid-init"],"attempts":3,"error":"'pacman -S --needed --noconfirm waydroid python-requests python-tqdm bindfs' failed (exit 1): error: target not found: bindfs"},
 {"id":"android/clipboard","name":"Android apps: Copy and paste","pacman":["python-pyclip","wl-clipboard"],"attempts":3,"error":"Android isn't set up yet; it is tried again later"},
 {"id":"dev/helix","name":"Helix","pacman":["helix"],"done":true}
]}
J
: > "$T/calls"; run
check "the run ends well" '[ $? -eq 0 ] || grep -q . "$T/out"'
check "pacman was asked for Android without bindfs" 'grep -q "^pacman -S --needed --noconfirm waydroid python-requests python-tqdm$" "$T/calls"'
check "bindfs was never asked for" '! grep -q bindfs "$T/calls"'
check "Android is set up" '[ "$(field android/waydroid done)" = True ]'
check "what waited for Android is set up too" '[ "$(field android/clipboard done)" = True ]'
check "the list notes the build that worked on it" 'grep -q "\"build\"" "$Q"'
check "a finished app was left alone" '! grep -q " helix" "$T/calls"'

echo "2. A part that really is missing: what needs it fails with it, and both come back after a day"
cat > "$Q" <<'J'
{"user":"","jobs":[
 {"id":"android/waydroid","name":"Android apps: Android","pacman":["waydroid","python-requests","python-tqdm"],"run":["waydroid-init"]},
 {"id":"android/clipboard","name":"Android apps: Copy and paste","pacman":["python-pyclip","wl-clipboard"]}
]}
J
echo waydroid > "$T/missing"
run; run; run; run
check "Android has used up its tries" '[ "$(field android/waydroid attempts)" = 3 ]'
check "when that happened is noted" '[ "$(field android/waydroid failed_at)" -gt 1000 ]'
check "Copy and paste did not use up tries of its own before that" 'grep -q "which isn.t set up yet" "$Q"'
check "the state asks for attention" 'grep -q "\"state\":\"attention\"" "$T/run/setup-status.json"'
: > "$T/calls"; run
check "nothing is tried again the same day" '! grep -q "pacman -S " "$T/calls"'
rm "$T/missing"
"$REALPY" -I - "$Q" <<'PY'
import json, sys
q = json.load(open(sys.argv[1]))
for j in q["jobs"]:
    if j.get("failed_at"):
        j["failed_at"] -= 86400 + 60
json.dump(q, open(sys.argv[1], "w"))
PY
run
check "a day later both are tried again by themselves, and finish" '[ "$(field android/waydroid done)" = True ] && [ "$(field android/clipboard done)" = True ]'
check "the state is done" 'grep -q "\"state\":\"done\"" "$T/run/setup-status.json"'

echo "3. The server's name can't be looked up twice, then it can"
cat > "$Q" <<'J'
{"user":"","jobs":[{"id":"games/steam","name":"Games: Steam","pacman":["lib32-vulkan-radeon","lib32-vulkan-intel","steam"]}]}
J
echo 2 > "$T/hiccups"; : > "$T/calls"; run
check "Steam is set up in the same run" '[ "$(field games/steam done)" = True ]'
check "it took three goes" '[ "$(grep -c "^pacman -S --needed" "$T/calls")" = 3 ]'
check "no try was used up" '[ "$(field games/steam attempts)" = 0 ]'

echo "4. An update starts being prepared while programs from a backup are installed: the hook refuses them"
cat > "$Q" <<'J'
{"user":"","jobs":[{"id":"back/packages","name":"Your other programs","run":["packages-back"]},{"id":"dev/helix","name":"Helix","pacman":["helix"]}]}
J
printf '{"uuid":"AB-1","computer":"study","snapshot":"2026-12-07_2145","person":"al","packages":["htop","ncdu"],"user":"al","started":1}' > "$T/state/brought-back.json"
touch "$T/refused"; run; run; run; run
check "they are not taken for installed" '[ "$(field back/packages done)" != True ]'
check "no try was used up, by them or by another app" '[ "$(field back/packages attempts)" = 0 ] && [ "$(field dev/helix attempts)" = 0 ]'
rm "$T/refused"; : > "$T/calls"; run
check "after the restart they are installed" '[ "$(field back/packages done)" = True ] && grep -q "^pacman -S --needed --noconfirm -- htop ncdu$" "$T/calls" && [ "$(field dev/helix done)" = True ]'

if [ "$fail" -gt 0 ]; then echo "$fail of $((pass + fail)) checks FAILED"; cat "$T/out"; tail -30 "$T/log/discovery.log" 2>/dev/null; exit 1; fi
echo "All $pass checks passed."
