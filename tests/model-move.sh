#!/usr/bin/env bash
# Exercise the real move script with disposable data, not a mounted drive or service.
set -euo pipefail
cd "$(dirname "$0")/.."
REAL_RSYNC=$(command -v rsync) || { echo 'rsync is required'; exit 1; }
export REAL_RSYNC
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir "$T/bin"
cat > "$T/bin/findmnt" <<'STUB'
#!/usr/bin/env bash
case "$*" in *FSTYPE*) echo ext4;; *) echo "$DEST";; esac
STUB
cat > "$T/bin/df" <<'STUB'
#!/bin/sh
printf 'Avail\n1000000000000\n'
STUB
cat > "$T/bin/pgrep" <<'STUB'
#!/bin/sh
exit 1
STUB
cat > "$T/bin/rsync" <<'STUB'
#!/usr/bin/env bash
# Failed verification may print nothing to stdout, just as a real read error can.
if [[ "$1" == -n && "${FAIL_CHECK:-}" == 1 ]]; then
    echo "simulated rsync read error" >&2
    exit 23
fi
"$REAL_RSYNC" "$@" || exit $?
# Simulate silent corruption after a successful copy, preserving time and size.
if [[ "$1" != -n && ( "${CORRUPT_COPY:-}" == 1 || ( "${CORRUPT_COPY:-}" == once && ! -e "$HOME/corrupted" ) ) ]]; then
    touch "$HOME/corrupted"
    dest="${@: -1}"
    touch -r "$dest/model.bin" "$dest/stamp"
    printf 'WRONG' > "$dest/model.bin"
    touch -r "$dest/stamp" "$dest/model.bin"
    rm "$dest/stamp"
fi
STUB
# This test never accesses an Ollama installation even if the host has one.
cat > "$T/bin/ollama" <<'STUB'
#!/bin/sh
exit 1
STUB
cat > "$T/bin/sudo" <<'STUB'
#!/bin/sh
exit 1
STUB
# The production script refuses root intentionally. Check runs tests as root,
# so simulate the unprivileged caller; every path is inside the test directory.
cat > "$T/bin/id" <<'STUB'
#!/bin/sh
echo 1000
STUB
chmod +x "$T/bin/"*
export PATH="$T/bin:$PATH"
prepare() {
    export HOME="$T/$1/home" DEST="$T/$1/drive"
    SRC="$HOME/.local/share/discovery/local-ai-addons"
    mkdir -p "$SRC" "$DEST"
    printf 'RIGHT' > "$SRC/model.bin"
}
prepare failed
if FAIL_CHECK=1 bash tools/move-ai-models.sh "$DEST" > "$T/failed.log" 2>&1; then
    echo 'FAIL: a failed verification was accepted'; exit 1
fi
[[ ! -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT ]]
prepare corrupt
if CORRUPT_COPY=1 bash tools/move-ai-models.sh "$DEST" > "$T/corrupt.log" 2>&1; then
    echo 'FAIL: identical-size corrupted data was accepted'; exit 1
fi
[[ ! -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT ]]
# Wrong once, as from a loose cable: what differs is copied again.
prepare once
CORRUPT_COPY=once bash tools/move-ai-models.sh "$DEST" > "$T/once.log" 2>&1
[[ -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT ]]
prepare good
bash tools/move-ai-models.sh "$DEST" > "$T/good.log" 2>&1
[[ -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT && ! -e "$SRC.old-before-move" ]]
bash tools/move-ai-models.sh "$DEST" --undo > "$T/undo.log" 2>&1
[[ ! -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT ]]
# A stop between the source rename and creation of its link leaves this copy.
# Never link the app to an empty or changed destination on the next run.
prepare interrupted-missing
mv "$SRC" "$SRC.old-before-move"
if bash tools/move-ai-models.sh "$DEST" > "$T/interrupted-missing.log" 2>&1; then
    echo 'FAIL: an interrupted move with no destination was reported as done'; exit 1
fi
[[ ! -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT ]]
prepare interrupted-bad
mv "$SRC" "$SRC.old-before-move"
mkdir -p "$DEST/Local AI voice and pictures"
printf WRONG > "$DEST/Local AI voice and pictures/model.bin"
if bash tools/move-ai-models.sh "$DEST" > "$T/interrupted-bad.log" 2>&1; then
    echo 'FAIL: an interrupted move with a changed destination was reported as done'; exit 1
fi
[[ ! -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT && "$(cat "$DEST/Local AI voice and pictures/model.bin")" == WRONG ]]
prepare interrupted-good
mv "$SRC" "$SRC.old-before-move"
cp -a "$SRC.old-before-move" "$DEST/Local AI voice and pictures"
bash tools/move-ai-models.sh "$DEST" > "$T/interrupted-good.log" 2>&1
[[ -L "$SRC" && "$(cat "$SRC/model.bin")" == RIGHT && ! -e "$SRC.old-before-move" ]]
echo 'All 8 model move checks passed.'
