#!/bin/bash
# Exercise the box and aur entry points without touching real containers.
set -eu
exec </dev/null
root="$(cd "$(dirname "$0")/.." && pwd)"
t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT
export HOME="$t/home" XDG_DATA_HOME="$t/data" PATH="$t/bin:$PATH"
state="$XDG_DATA_HOME/discovery-boxes"
mkdir -p "$t/bin" "$state/arch" "$HOME/.local/bin"
cp "$root/iso/airootfs/usr/lib/discovery/bin/box" "$t/bin/aur"
printf '#!/bin/sh\nexit 0\n' > "$t/bin/podman"
cat > "$t/bin/distrobox" <<'STUB'
#!/bin/bash
cat >/dev/null # the real one reads what is waiting for it
shift 3 # enter NAME --
case "$1" in
    env) [[ ${!#} != missing ]] ;;
    paru) [[ ${!#} != refuse && ${2:-} != -Syu ]] ;;
    pacman) if [ "$2" = -Qlq ]; then
        echo /usr/share/applications/test.desktop
        [ ! -f "$HOME/test-command" ] || printf '%s\n' /usr/bin/shortcut /usr/bin/second
    fi ;;
    find) [ ! -f "$HOME/offline" ] || exit 1
        printf '%s\n' Base.desktop 'New App.desktop' ;;
    distrobox-export) echo "$*" >> "$HOME/exports"
        [ ! -f "$HOME/fail-export" ] || exit 1
        if [ "$2" = --bin ]; then
            printf '#!/bin/sh\n# distrobox_binary\n# name: arch\n' > "$5/${3##*/}"
        fi ;;
esac
STUB
chmod +x "$t/bin/"{podman,distrobox,aur}
printf 'Base.desktop\n' > "$state/arch.apps"
# A later success must not mask an earlier failed package in the same request.
if aur install missing good; then echo 'failed install reported success'; exit 1; fi
if aur update; then echo 'failed update reported success'; exit 1; fi
mkdir -p "$HOME/.local/share/applications"
touch "$HOME/.local/share/applications/arch-test.desktop"
printf '#!/bin/sh\n# distrobox_binary\n# name: arch\n' > "$HOME/.local/bin/shortcut"
echo 'refuse shortcut' > "$state/arch.bins"
: > "$HOME/exports"
if aur remove refuse; then echo 'failed removal reported success'; exit 1; fi
test -f "$HOME/.local/bin/shortcut"
grep -qx 'refuse shortcut' "$state/arch.bins"
test ! -s "$HOME/exports"
test -f "$HOME/.local/share/applications/arch-test.desktop"
echo 'good shortcut' > "$state/arch.bins"
aur remove good
test ! -e "$HOME/.local/bin/shortcut"
test ! -e "$HOME/.local/share/applications/arch-test.desktop"
test ! -s "$state/arch.bins"
# Installing an AUR command must not overwrite a same-named user command.
touch "$HOME/test-command"
printf 'my own command\n' > "$HOME/.local/bin/shortcut"
aur install good
grep -Fxq 'my own command' "$HOME/.local/bin/shortcut"
# A command actually exported by Discovery can still be removed on request.
rm "$HOME/.local/bin/shortcut"
aur install good
grep -Fxq '# distrobox_binary' "$HOME/.local/bin/shortcut"
grep -Fxq 'good shortcut' "$state/arch.bins"
test "$(grep -c shortcut "$state/arch.bins")" = 1
# Every command comes along, not only the first, and again makes no second note.
grep -Fxq '# distrobox_binary' "$HOME/.local/bin/second"
if aur install good 2>&1 | grep -q 'already have a command'; then echo 'its own command was taken for the person'"'"'s'; exit 1; fi
test "$(grep -c shortcut "$state/arch.bins")" = 1
# If the user has replaced the wrapper since, don't delete their replacement.
printf 'my edited command\n' > "$HOME/.local/bin/shortcut"
aur remove good
grep -Fxq 'my edited command' "$HOME/.local/bin/shortcut"
test ! -s "$state/arch.bins"
# A different box's wrapper is not ours either.
printf '#!/bin/sh\n# distrobox_binary\n# name: debian\n' > "$HOME/.local/bin/shortcut"
echo 'good shortcut' > "$state/arch.bins"
aur remove good
grep -Fxq '# name: debian' "$HOME/.local/bin/shortcut"
rm "$HOME/.local/bin/shortcut"
# A dangling symlink is a user's existing command too.
ln -s "$HOME/not-installed-yet" "$HOME/.local/bin/shortcut"
aur install good
test -L "$HOME/.local/bin/shortcut"
test ! -e "$HOME/not-installed-yet"
rm "$HOME/test-command" "$HOME/.local/bin/shortcut"
# The whole-box removal path is also guarded.
cp "$root/iso/airootfs/usr/lib/discovery/bin/box" "$t/bin/box"
chmod +x "$t/bin/box"
printf 'my other command\n' > "$HOME/.local/bin/shortcut"
printf '#!/bin/sh\n# distrobox_binary\n# name: arch\n' > "$HOME/.local/bin/box-command"
printf 'good shortcut\ngood box-command\n' > "$state/arch.bins"
box --remove arch
grep -Fxq 'my other command' "$HOME/.local/bin/shortcut"
test ! -e "$HOME/.local/bin/box-command"
rm "$HOME/.local/bin/shortcut"
# A failed export stays eligible, including desktop filenames with spaces.
printf 'Base.desktop\n' > "$state/arch.apps"
touch "$HOME/fail-export"
aur install good
grep -qx 'Base.desktop' "$state/arch.apps"
if grep -qx 'New App.desktop' "$state/arch.apps"; then exit 1; fi
rm "$HOME/fail-export"
: > "$HOME/exports"
aur install good
grep -Fxq 'distrobox-export --app /usr/share/applications/New App.desktop' "$HOME/exports"
grep -Fxq 'New App.desktop' "$state/arch.apps"
# An app removed inside the box leaves the app list; one still there stays.
entries="$HOME/.local/share/applications"
printf 'Base.desktop\nNew App.desktop\nGone App.desktop\n' > "$state/arch.apps"
touch "$entries/arch-Gone App.desktop" "$entries/arch-New App.desktop" "$entries/arch.desktop"
touch "$HOME/offline"
aur install good
test -e "$entries/arch-Gone App.desktop" # the box could not be asked
rm "$HOME/offline"
aur install good
test ! -e "$entries/arch-Gone App.desktop"
test -e "$entries/arch-New App.desktop"
printf 'Base.desktop\nNew App.desktop\n' > "$state/arch.apps"
touch "$HOME/offline"
aur install good
grep -Fxq 'New App.desktop' "$state/arch.apps"
rm "$HOME/offline"
# The AUR helper could not be added: the half-made box goes, so the next try makes it again.
cat > "$t/bin/podman" <<'STUB'
#!/bin/sh
[ -f "$HOME/made" ]
STUB
cat > "$t/bin/distrobox" <<'STUB'
#!/bin/bash
echo "$*" >> "$HOME/boxlog"
case "$1 ${4:-}" in
    create*) touch "$HOME/made" ;;
    rm*) rm -f "$HOME/made" ;;
    "enter sh") [ -f "$HOME/aur-up" ] ;;
    "enter find") printf 'Base.desktop\n'; [ ! -f "$HOME/used" ] || printf 'Typed.desktop\n' ;;
    "enter ") touch "$HOME/used" ;; # an app was installed in its terminal
esac
STUB
if aur install good; then echo 'a box without its helper was kept'; exit 1; fi
test ! -e "$HOME/made"
touch "$HOME/aur-up"
aur
test -e "$HOME/made"
grep -q 'distrobox-export --app /usr/share/applications/Typed.desktop' "$HOME/boxlog"
if grep -q 'export --app /usr/share/applications/Base.desktop' "$HOME/boxlog"; then exit 1; fi
# Cut short before its helper was in (Ctrl-C, a power cut): the next time adds it,
# and the box that is there isn't made twice. A whole one isn't asked again.
rm "$state/arch.apps"
: > "$HOME/boxlog"
aur
grep -q 'paru-bin' "$HOME/boxlog"
if grep -q '^create' "$HOME/boxlog"; then exit 1; fi
if grep -q 'export --app /usr/share/applications/Base.desktop' "$HOME/boxlog"; then exit 1; fi
: > "$HOME/boxlog"
aur
if grep -q 'paru-bin' "$HOME/boxlog"; then exit 1; fi
# A box made by hand with the same name is left as it is.
rm "$state/arch.apps" "$state/arch.used"
: > "$HOME/boxlog"
aur
if grep -q 'paru-bin' "$HOME/boxlog"; then exit 1; fi
# Three months in a drawer: the box used the day before stays. Only one left
# unused through eight weekly looks goes.
touch "$HOME/made"
rm -f "$entries/arch-"*.desktop "$state/arch.bins"
touch -d '92 days ago' "$state/arch.used"
box --tidy
box --tidy
test -e "$HOME/made"
test "$(wc -l < "$state/arch.idle")" = 1
seq 1 7 > "$state/arch.idle"
box --tidy
test ! -e "$HOME/made"
touch "$HOME/made" "$state/arch.used"
seq 1 9 > "$state/arch.idle"
touch -d '1 hour ago' "$state/arch.idle"
box --tidy
test -e "$HOME/made"
test "$(wc -l < "$state/arch.idle")" = 1
rm "$state/arch.idle" "$state/arch.used"
# A home/data directory with spaces is ordinary; recognise a system-only
# package from its complete archive path rather than fragments of the path.
export XDG_DATA_HOME="$t/data with spaces"
state="$XDG_DATA_HOME/discovery-boxes"
mkdir -p "$state/arch"
touch "$HOME/made"
cat > "$t/bin/distrobox" <<'STUB'
#!/bin/bash
shift 3
case "$1" in
    env)
        dest=${2#PKGDEST=}
        touch -d '+2 seconds' "$dest/test-1-1-any.pkg.tar.zst" ;;
    find) : ;;
    pacman) : ;;
esac
STUB
cat > "$t/bin/bsdtar" <<'STUB'
#!/bin/bash
printf '%s\n' "$2" >> "$HOME/archive-paths"
[ -f "$2" ] || exit 1
if [ "$1" = -tf ]; then echo usr/lib/systemd/system/test.service; fi
STUB
chmod +x "$t/bin/bsdtar"
aur install test < /dev/null > "$t/path-result" 2>&1 || { cat "$t/path-result"; exit 1; }
grep -Eqx "$state/arch/.built/[A-Za-z0-9]+/test-1-1-any.pkg.tar.zst" "$HOME/archive-paths"
# What it built is gone again, and another terminal's build is left alone.
test -z "$(ls "$state/arch/.built")"
mkdir "$state/arch/.built/other"; touch "$state/arch/.built/other/theirs.pkg.tar.zst"
aur install test < /dev/null > "$t/path-result" 2>&1
test -f "$state/arch/.built/other/theirs.pkg.tar.zst"
grep -Fq 'has parts that only work on the system itself' "$t/path-result"
echo 'Dev-box regression checks passed (including AUR archive paths with spaces)'
