#!/bin/bash
# Opening an Android app file: what is said must be what happened.
set -eu
cd "$(dirname "$0")/.."
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cat >"$d/waydroid" <<'W'
#!/bin/bash
if [ "$1" = status ]; then echo "Session: $STATE"; exit 0; fi
[ -z "${BAD:-}" ] || echo "[12:00:00] ERROR: WayDroid session is stopped"
W
printf '#!/bin/bash\n' >"$d/sleep"
printf '#!/bin/bash\nshift 2; echo "$*"\n' >"$d/notify-send"
chmod +x "$d"/*
try() { env "$@" PATH="$d:$PATH" bash iso/airootfs/usr/lib/discovery/bin/apk-install /tmp/game.apk --yes 2>/dev/null || true; }
says() { if ! grep "$1" <<<"$2" >/dev/null; then echo "FAIL: expected '$1', got: $2"; exit 1; fi; }
says "^Installed into Android" "$(try STATE=RUNNING)"
says "could not be installed" "$(try STATE=RUNNING BAD=1)"
says "Android didn't start" "$(try STATE=STOPPED)"
# Sign-in and the background setup can start the pending-store worker at
# the same time. Both see the same APK, but it must be installed only once.
mkdir -p "$d/pending" "$d/home"
touch "$d/pending/com.example.store.apk"
export HOME="$d/home" DISCOVERY_ANDROID_PENDING="$d/pending" PATH="$d:$PATH"
export INSTALL_LOG="$d/install-log" INSTALL_BARRIER="$d/barrier"
mkdir "$INSTALL_BARRIER"
cat > "$d/sleep" <<'W'
#!/bin/bash
if [ "$1" = 20 ]; then
    touch "$INSTALL_BARRIER/$$"
    for _ in $(seq 1 100); do
        [ "$(find "$INSTALL_BARRIER" -type f | wc -l)" -ge 2 ] && exit 0
        /bin/sleep 0.01
    done
    exit 1
fi
W
printf '#!/bin/sh\nexit 0\n' > "$d/pgrep"
cat > "$d/waydroid" <<'W'
#!/bin/bash
if [ "$1" = status ]; then echo 'Session: RUNNING'; exit 0; fi
echo "$3" >> "$INSTALL_LOG"
/bin/sleep 0.3
W
chmod +x "$d/pgrep" "$d/waydroid"
# Give both copies a chance to arrive before the first install finishes.
timeout 10 bash iso/airootfs/usr/lib/discovery/bin/android-pending > "$d/one" 2>&1 & a=$!
timeout 10 bash iso/airootfs/usr/lib/discovery/bin/android-pending > "$d/two" 2>&1 & b=$!
wait "$a"
wait "$b"
[ "$(wc -l < "$INSTALL_LOG")" = 1 ] || { echo 'FAIL: app store installed more than once'; exit 1; }
[ "$(wc -l < "$HOME/.local/state/discovery/android-apps-installed")" = 1 ]
[ "$(cat "$d/one" "$d/two" | grep -c 'Android app stores are ready')" = 1 ]
# One that Android turns down is tried three times, not every minute for good.
rm "$HOME/.local/state/discovery/android-apps-installed"; : > "$INSTALL_LOG"
printf '#!/bin/sh\nexit 0\n' > "$d/sleep"
sed -i 's/^.bin.sleep 0.3$/echo "ERROR: no"/' "$d/waydroid"
timeout 20 bash iso/airootfs/usr/lib/discovery/bin/android-pending
[ "$(wc -l < "$INSTALL_LOG")" = 3 ] || { echo 'FAIL: a broken app store was not given up'; exit 1; }
echo "android: ok"
