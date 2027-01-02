#!/bin/bash
# A zip or tar file opened from an app: unpacked beside it, never over anything.
set -eu
cd "$(dirname "$0")/.."
samples=$PWD/tests/vm/samples
bin=$PWD/iso/airootfs/usr/lib/discovery/bin/open-archive
command -v bsdtar >/dev/null || { echo "archives: bsdtar not installed, skipped"; exit 0; }
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mkdir "$d/bin" "$d/home" "$d/in"
# shellcheck disable=SC2016
printf '#!/bin/bash\necho "OPEN $1"\n' >"$d/bin/xdg-open"
printf '#!/bin/bash\nshift 2; echo "NOTE $*"\n' >"$d/bin/notify-send"
chmod +x "$d"/bin/*
run() { HOME="$d/home" PATH="$d/bin:$PATH" bash "$bin" "$1" 2>/dev/null || true; }
is() { [ "$1" = "$2" ] || { echo "FAIL: expected '$2', got '$1'"; exit 1; }; }
cd "$d/in"
mkdir -p "a folder/deep"; echo one >"a folder/deep/x.txt"; echo two >loose.txt; echo three >"b c.txt"
bsdtar -a -cf one.zip "a folder"; bsdtar -a -cf "two things.zip" loose.txt "b c.txt"; bsdtar -czf set.tar.gz loose.txt "a folder"; bsdtar -a -cf seven.7z loose.txt
is "$(run one.zip)" "OPEN $d/in/a folder 2"
is "$(cat "a folder 2/deep/x.txt")" one
is "$(run "two things.zip")" "OPEN $d/in/two things"
is "$(run "two things.zip")" "OPEN $d/in/two things 2"
is "$(cat "two things/b c.txt")" three
is "$(run set.tar.gz)" "OPEN $d/in/set"
is "$(run seven.7z)" "OPEN $d/in/seven"
head -c 60 one.zip >cut.zip
is "$(run cut.zip)" "NOTE cut.zip could not be unpacked It may be damaged, or not downloaded to the end."
cp "$samples/locked.zip" "$samples/locked.7z" .
is "$(run locked.zip)" "NOTE locked.zip needs a password Right-click it in Files and choose Extract to type it."
is "$(run locked.7z)" "NOTE locked.7z needs a password Get File Roller from the store, and open it again."
is "$(run gone.zip)" "NOTE The file could not be opened It is no longer there."
# A second extraction (or another app) can create the chosen folder between
# the name check and the final move. Reproduce that exact ordering.
export REAL_MV
REAL_MV=$(command -v mv)
cat > "$d/bin/mv" <<'STUB'
#!/bin/bash
to="${@: -1}"
if [[ "${to##*/}" == race && ! -e "$to" ]]; then
    mkdir "$to"
    stat -c %i "$to" > "$to.inode"
fi
exec "$REAL_MV" "$@"
STUB
chmod +x "$d/bin/mv"
bsdtar -a -cf race.zip loose.txt
is "$(run race.zip)" "OPEN $d/in/race 2"
is "$(stat -c %i race)" "$(cat race.inode)"
[ ! -e race/loose.txt ] || { echo "FAIL: replaced existing directory"; exit 1; }
is "$(cat "race 2/loose.txt")" two

# A file that tries to land outside its folder.
python3 -I - <<'P'
import zipfile
with zipfile.ZipFile("bad.zip", "w") as z:
    z.writestr("../../escaped.txt", "no"); z.writestr("fine.txt", "yes")
P
mkdir .unpacking-abcdef .unpacking-ghijkl
touch -d '3 days ago' .unpacking-abcdef
run bad.zip >/dev/null
# What a power cut left days ago goes; one that may be at work stays.
[ ! -e .unpacking-abcdef ] || { echo "FAIL: old leftovers stayed"; exit 1; }
rmdir .unpacking-ghijkl || { echo "FAIL: one at work was taken away"; exit 1; }
if [ -e "$d/escaped.txt" ] || [ -e "$d/in/escaped.txt" ]; then echo "FAIL: a file escaped"; exit 1; fi
[ -z "$(find . -name '.unpacking-*')" ] || { echo "FAIL: leftovers"; exit 1; }
echo "archives: ok"
