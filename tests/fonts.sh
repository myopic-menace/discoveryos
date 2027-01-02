#!/bin/bash
# A font opened with a double-click: added once, never over another one.
set -eu
cd "$(dirname "$0")/.."
font=$PWD/tests/vm/samples/font.ttf
bin=$PWD/iso/airootfs/usr/lib/discovery/bin/add-font
command -v fc-scan >/dev/null || { echo "fonts: fontconfig not installed, skipped"; exit 0; }
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mkdir "$d/bin" "$d/home"
# shellcheck disable=SC2016
printf '#!/bin/bash\nshift 2; echo "NOTE $1"\n' >"$d/bin/notify-send"
chmod +x "$d"/bin/*
run() { env -u XDG_DATA_HOME HOME="$d/home" PATH="$d/bin:$PATH" bash "$bin" "$@" 2>/dev/null || true; }
is() { [ "$1" = "$2" ] || { echo "FAIL: expected '$2', got '$1'"; exit 1; }; }
mine=$d/home/.local/share/fonts
is "$(run "$font")" "NOTE Sample Hand added to your fonts"
cmp -s "$font" "$mine/font.ttf" || { echo "FAIL: the font is not there"; exit 1; }
is "$(run "$font")" "NOTE You already have Sample Hand"
echo "another" >"$mine/font.ttf"
is "$(run "$font")" "NOTE Sample Hand added to your fonts"
is "$(cat "$mine/font.ttf")" another
is "$(find "$mine" -type f | wc -l)" 2
is "$(run "$font")" "NOTE You already have Sample Hand"
echo junk >"$d/torn.ttf"
is "$(run "$d/torn.ttf")" "NOTE torn.ttf could not be added"
[ ! -e "$mine/torn.ttf" ] || { echo "FAIL: a broken file was kept"; exit 1; }
[ -z "$(find "$mine" -name '.*')" ] || { echo "FAIL: a half font was left"; exit 1; }
echo "fonts: ok"
