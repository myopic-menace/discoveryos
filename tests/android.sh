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
echo "android: ok"
