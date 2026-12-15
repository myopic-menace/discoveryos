#!/bin/bash
# Exercise the box and aur entry points without touching real containers.
set -eu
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
shift 3 # enter NAME --
case "$1" in
    env) [[ ${!#} != missing ]] ;;
    paru) [[ ${!#} != refuse && ${2:-} != -Syu ]] ;;
    pacman) [ "$2" != -Qlq ] || echo /usr/share/applications/test.desktop ;;
    find) [ ! -f "$HOME/offline" ] || exit 1
        printf '%s\n' Base.desktop 'New App.desktop' ;;
    distrobox-export) echo "$*" >> "$HOME/exports"
        [ ! -f "$HOME/fail-export" ] ;;
esac
STUB
chmod +x "$t/bin/"{podman,distrobox,aur}
printf 'Base.desktop\n' > "$state/arch.apps"
# A later success must not mask an earlier failed package in the same request.
if aur install missing good; then echo 'failed install reported success'; exit 1; fi
if aur update; then echo 'failed update reported success'; exit 1; fi
mkdir -p "$HOME/.local/share/applications"
touch "$HOME/.local/share/applications/arch-test.desktop" "$HOME/.local/bin/shortcut"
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
touch "$HOME/offline"
aur install good
grep -Fxq 'New App.desktop' "$state/arch.apps"
echo 'Dev-box regression checks passed'
