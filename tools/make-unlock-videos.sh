#!/bin/bash
# Records Ground Control's "Play it" previews from the real unlock screens:
# Plymouth's X11 renderer draws each design into Xvfb while a password is
# typed and the unlock is reported, and ffmpeg records it.
#
#   sudo bash tools/make-unlock-videos.sh
#
# Needs: plymouth (with renderers/x11.so), xorg-server-xvfb, xdotool, ffmpeg
# (with libvpx). Writes iso/airootfs/usr/share/discovery/unlock-previews/NAME.webm.
# Run it again after changing a design. It replaces the themes installed in
# /usr/share/plymouth/themes on the computer it runs on, so use a build box.
set -eu
cd "$(dirname "$0")/.."
SRC="$PWD/iso/airootfs/usr/share/plymouth/themes"
OUT="$PWD/iso/airootfs/usr/share/discovery/unlock-previews"
WORK="$(mktemp -d)"
trap 'plymouth quit 2>/dev/null || true; kill "$XVFB" 2>/dev/null || true; rm -rf "$WORK"' EXIT
export DISPLAY=:97
Xvfb :97 -screen 0 1920x1200x24 >/dev/null 2>&1 &
XVFB=$!
sleep 1

record() { # folder short-name seconds
    local theme=$1 name=$2 secs=$3 w=""
    rm -rf "/usr/share/plymouth/themes/$theme"
    cp -r "$SRC/$theme" "/usr/share/plymouth/themes/$theme"
    plymouth quit 2>/dev/null || true; sleep 0.5
    # shellcheck disable=SC2016  # $(tty) is for the small script
    printf '#!/bin/bash\nexec plymouthd --no-daemon --tty=$(tty) --kernel-command-line="quiet splash plymouth.ignore-serial-consoles plymouth.splash=%s"\n' "$theme" > "$WORK/run.sh"
    chmod +x "$WORK/run.sh"
    script -q -c "$WORK/run.sh" /dev/null >/dev/null 2>&1 &
    sleep 1; plymouth --show-splash; sleep 1
    for x in $(xdotool search --name plymouthd); do xdotool getwindowgeometry "$x" | grep -q 1920x1200 && w=$x; done
    xdotool windowfocus "$w" 2>/dev/null || true
    ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 30 -video_size 1920x1200 -i :97 -t 12.5 \
        -c:v libx264 -preset ultrafast -qp 0 "$WORK/raw.mkv" &
    local rec=$!
    sleep 0.6
    plymouth ask-for-password --prompt="Please enter passphrase for disk discovery" >/dev/null 2>&1 &
    sleep 1.2
    xdotool type --window "$w" --delay 300 "moonlit-sky"; sleep 0.8; xdotool key --window "$w" Return; sleep 1.2
    plymouth update --status="systemd-cryptsetup@discovery.service"
    wait "$rec"
    plymouth quit 2>/dev/null || true
    ffmpeg -y -loglevel error -i "$WORK/raw.mkv" -t "$secs" -c:v libvpx-vp9 -crf 36 -b:v 0 -row-mt 1 \
        -deadline good -cpu-used 2 -pix_fmt yuv420p -an "$OUT/$name.webm"
    echo "wrote $OUT/$name.webm"
}

record discovery horizon 9.5
record discovery-orbit orbit 9.5
record discovery-koi koi 12.5
