#!/usr/bin/env bash
# Puts HolyArrs in Jellyfin as a tab, has it download with the qBittorrent
# store app, and lets the Moonfin apps (TV, phone) ask it for films and shows.
# Everything is found by itself; the one thing asked for is a password to make
# up. Safe to run again. Jellyfin's server may be the system's own or the one
# from the store (Flathub).
#
#   curl -fsSL https://raw.githubusercontent.com/myopic-menace/discoveryos/main/tools/jellyfin-holyarrs/setup.sh | bash
#
# To take it all away again (movies, shows and downloads stay):
#   curl -fsSL https://raw.githubusercontent.com/myopic-menace/discoveryos/main/tools/jellyfin-holyarrs/setup.sh | bash -s -- --remove
#
# What it sets up:
#   /var/lib/holyarrs-app              HolyArrs itself, checked against the sum below
#                                      (DiscoveryOS keeps /opt and /usr read-only)
#   /var/lib/holyarrs                  its settings
#   /etc/systemd/system/holyarrs.service   runs it as you, reachable from this computer only
#   <Jellyfin>/plugins/HolyArrs tab    the tab (source: plugin/ beside this file)
#   <Jellyfin>/plugins/Moonbase_*      Moonfin's own plugin, if it isn't there yet
#   /etc/systemd/system/holyarrs-moonfin.service   passes Moonfin's requests to HolyArrs
#   qBittorrent's own settings         remote control on, for this computer only
#                                      (--remove puts back what was there before)
set -euo pipefail

VERSION=1.4.26
HOLYARRS_SUM=8a151b76c4b0bbcb6f1cef36f9b0c1fafe917e06f9de063a97f56b0a7c44ab08
TAB_SUM_12=35e2f0515e25fb1886b8d62e82db79d9ba640094a20e4ff3a1662e898d6bce9b
TAB_SUM_1011=70ebc3fc407f071eb18fc70ec2b8d0f53eb2e8993be5eb78a6304b977dce645f
# github.com/DMNerd/moonfin-holyarrs, built by build.sh
BRIDGE_SUM=e58ff8dcc27d7a21c7a34bb4362c6ec9e9a2737cf01a87bcb0eb51d7e4ffe5b3
MOONBASE=3.2.0
MOONBASE_SUM=1483801e320b1bcbe91420e92cb2e903591856329a1c3df8a5f169c554fc712d
MOONBASE_FROM="${MOONBASE_RELEASES:-https://github.com/Moonfin-Client/Plugin/releases/download}"
RELEASES="${HOLYARRS_RELEASES:-https://github.com/HolyArrs/HolyArrs/releases/download}"
HERE="${TAB_FROM:-https://raw.githubusercontent.com/myopic-menace/discoveryos/main/tools/jellyfin-holyarrs}"
QB=org.qbittorrent.qBittorrent
QB_CONF="$HOME/.var/app/$QB/config/qBittorrent/qBittorrent.conf"
JF=org.jellyfin.JellyfinServer
APP=/var/lib/holyarrs-app
DATA=/var/lib/holyarrs
UNIT=/etc/systemd/system/holyarrs.service
FIRST="$UNIT.d/first-run.conf"
URL=http://127.0.0.1:6262/holyarrs
BRIDGE_UNIT=/etc/systemd/system/holyarrs-moonfin.service
BRIDGE=http://127.0.0.1:15055

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
note() { printf '  %s\n' "$*"; }
die()  { printf '\n\033[1;31m%s\033[0m\n' "$*" >&2; exit 1; }

qb_open() { local all; all=$(flatpak ps --columns=application 2>/dev/null || true); grep -qx "$QB" <<< "$all"; }

# Jellyfin's server, either the system's (jellyfin.service) or the store's. The
# store's runs as the person, on its own or as a service they made themselves.
jf_start() {
    case "$jf_kind" in
        system) sudo systemctl start jellyfin.service ;;
        service) systemctl --user start jellyfin.service ;;
        # Not its usual command: that one opens the browser as well.
        store) jf_pid >/dev/null || setsid -f flatpak run --command=jellyfin "$JF" --service >/dev/null 2>&1 < /dev/null ;;
    esac
}
jf_pid() { pgrep -u "$(id -u)" -x jellyfin; }
jf_stop() {
    case "$jf_kind" in
        system) sudo systemctl stop jellyfin.service; return ;;
        service) systemctl --user stop jellyfin.service ;;
        # Asked to end, so that it can finish what it's writing.
        store) pkill -TERM -u "$(id -u)" -x jellyfin || true ;;
    esac
    for _ in $(seq 30); do jf_pid >/dev/null || return 0; sleep 1; done
    flatpak kill "$JF" 2>/dev/null || true
    sleep 2
}

# Moonbase's settings, while Jellyfin is stopped: "on" points it at HolyArrs,
# "off" undoes that. A Seerr that somebody set up there themselves stays.
moonbase() {
    sudo python3 -I - "$1" "$jf/plugins/configurations" "$BRIDGE" <<'PY'
import os, shutil, sys
import xml.etree.ElementTree as ET
what, folder, url = sys.argv[1:]
path = os.path.join(folder, "Moonfin.Server.xml")
if os.path.exists(path):
    tree = ET.parse(path)
elif what == "on":
    tree = ET.ElementTree(ET.Element("PluginConfiguration"))
else:
    sys.exit()
root = tree.getroot()
def put(name, value):
    e = root.find(name)
    if e is None:
        e = ET.SubElement(root, name)
    e.attrib.clear()
    e.text = value
now = (root.findtext("SeerrUrl") or "").strip()
if what == "on" and now not in ("", url):
    print("  Moonfin asks another Seerr already, so that was left as it is: " + now)
    sys.exit()
if what == "off" and now != url:
    sys.exit()
put("SeerrEnabled", "true" if what == "on" else "false")
put("SeerrUrl", url if what == "on" else "")
put("SeerrDisplayName", "HolyArrs" if what == "on" else "")
own = os.stat(path if os.path.exists(path) else os.path.dirname(folder))
if not os.path.isdir(folder):
    os.mkdir(folder)
    os.chown(folder, own.st_uid, own.st_gid)
with open(path + ".new", "wb", opener=lambda p, fl: os.open(p, fl, 0o600)) as f:
    tree.write(f, encoding="utf-8", xml_declaration=True)
os.chown(path + ".new", own.st_uid, own.st_gid)
os.replace(path + ".new", path)
if what == "off":
    # The sign-ins it kept for HolyArrs.
    shutil.rmtree(os.path.join(folder, "Moonfin", "seerr-sessions"), ignore_errors=True)
PY
}

# qBittorrent's settings, while it is closed. Only what this setup wrote goes
# back to how it was before it; everything else in there stays as it is now.
qb_back() {
    python3 -I - "$QB_CONF" "$HOME/.var/app/$QB/data/qBittorrent/BT_backup" <<'PY'
import glob, json, os, shutil, sys
conf, torrents = sys.argv[1:]
kept = conf + ".before-holyarrs"
P = "[Preferences]"
KEYS = [r"WebUI\Port", r"WebUI\Address", r"WebUI\Enabled", r"WebUI\HTTPS\Enabled", r"WebUI\UseUPnP", r"WebUI\Username", r"WebUI\Password_PBKDF2"]

def read(path):
    # As bytes that come back out the same, whatever is in there.
    return open(path, encoding="utf-8", errors="surrogateescape").read().splitlines() if os.path.exists(path) else []
def values(lines):
    now, out = None, {}
    for l in lines:
        if l.startswith("["):
            now = l.strip()
        elif now == P and "=" in l:
            k, v = l.split("=", 1)
            out.setdefault(k, v)
    return {k: v for k, v in out.items() if k in KEYS}
def write(path, text):
    old = os.stat(path)
    with open(path + ".new", "w", encoding="utf-8", errors="surrogateescape", opener=lambda p, fl: os.open(p, fl, 0o600)) as f:
        f.write(text)
    os.chmod(path + ".new", old.st_mode & 0o777)
    os.replace(path + ".new", path)
def ours(v):
    # How the setup switches it on: nobody else picks just this.
    return (v.get(KEYS[0]) in ("18080", "18081", "18082", "18083") and v.get(KEYS[1]) == "127.0.0.1"
            and v.get(KEYS[5], "admin").strip('"') == "admin")

lines = read(conf)
now, before = values(lines), values(read(kept))
if ours(before) and before.get(KEYS[2]) == "true":
    before = {}  # kept by a second run of the first version, so not the person's
was_on = before.get(KEYS[2]) == "true"
if was_on:
    # It was in use before: only the name and password were touched.
    back = KEYS[5:] if now.get(KEYS[5], "admin").strip('"') == (before.get(KEYS[5], "").strip('"') or "admin") else []
else:
    back = KEYS if ours(now) else []
if back:
    # As it was until now, in case more was changed there than can be told.
    shutil.copy2(conf, conf + ".with-holyarrs")
    out, section, done = [], None, set()
    for l in lines:
        if l.startswith("["):
            section = l.strip()
        k = l.split("=", 1)[0]
        if section == P and "=" in l and k in back:
            if k in before and k not in done:
                out.append(f"{k}={before[k]}")
                done.add(k)
            continue
        out.append(l)
    missing = [k for k in back if k in before and k not in done]
    if missing:
        at = out.index(P) + 1
        out[at:at] = [f"{k}={before[k]}" for k in missing]
    write(conf, "\n".join(out) + "\n")
    if os.path.exists(kept):
        os.remove(kept)
    print("  qBittorrent's remote control is " + ("back to its earlier password." if was_on else "off again, as before."))
elif now.get(KEYS[2]) == "true":
    print("  You changed qBittorrent's remote control yourself, so it stays as it is now.")

# The label HolyArrs gives its downloads, unless one still has it.
path = os.path.join(os.path.dirname(conf), "categories.json")
try:
    labels = json.load(open(path, encoding="utf-8"))
    used = any(b"holyarrs" in open(f, "rb").read() for f in glob.glob(glob.escape(torrents) + "/*"))
    if "holyarrs" in labels and not used:
        del labels["holyarrs"]
        write(path, json.dumps(labels, indent=4, ensure_ascii=False) + "\n")
except (OSError, ValueError):
    pass
PY
}

# Takes everything away again. It doesn't need Jellyfin or qBittorrent to work,
# or to be there still, and may be run again if it was cut short.
remove() {
    local jf="" was=0 pid="" save="" folders="" folder d f own_moonbase=0
    sudo -v || die "This needs your password to go on. Nothing was changed."
    if [ -e "$QB_CONF" ] && qb_open; then
        say "Close qBittorrent now: its menu File, then Exit."
        note "(The window's X can leave it running.) This goes on by itself once it's closed."
        while qb_open; do sleep 1; done
    fi
    say "Taking HolyArrs away"
    save=$(sudo sed -n 's/^Environment="HOLYARRS_SAVE_PATH=\(.*\)"$/\1/p' "$UNIT" 2>/dev/null | sed 's/%%/%/g' || true)
    folders=$(sudo sed -n 's/^WantsMountsFor="\(.*\)"$/\1/p' "$UNIT" 2>/dev/null | sed 's/%%/%/g' || true)
    sudo systemctl disable --now holyarrs.service holyarrs-moonfin.service 2>/dev/null || true
    [ ! -e "$QB_CONF" ] || qb_back

    if [ "$jf_kind" = system ]; then
        if systemctl is-active -q jellyfin.service; then was=1; pid=$(systemctl show -p MainPID --value jellyfin.service); fi
        [ -z "$pid" ] || jf=$(jf_told "$pid")
        jf="${jf:-/var/lib/jellyfin}"
    else
        jf="$HOME/.var/app/$JF/data/jellyfin"
        if jf_pid >/dev/null; then was=1; fi
    fi
    if sudo test -d "$jf/plugins"; then
        [ "$was" = 0 ] || jf_stop
        moonbase off
        # Moonbase goes only if it came from here.
        if sudo test -e "$DATA/.moonbase"; then own_moonbase=1; fi
        if [ "$own_moonbase" = 1 ]; then sudo rm -rf "$jf"/plugins/Moonbase_* "$jf/plugins/configurations/Moonfin.Server.xml" "$jf/plugins/configurations/Moonfin"; fi
        sudo rm -rf "$jf/plugins/HolyArrs tab" "$jf/plugins/configurations/Jellyfin.Plugin.HolyArrsTab.xml"
        [ "$was" = 0 ] || jf_start
    fi

    # The small hidden files HolyArrs marks the library folders with. What it
    # may have set aside there when it swapped a file for a better one is theirs.
    while IFS= read -r folder; do
        [ -d "$folder" ] || continue
        sudo find "$folder" -maxdepth 1 -type f -name '.holyarrs-folder-*' -delete
        for d in "$folder"/.holyarrs-replaced "$folder"/.holyarrs-replaced-gone "$folder"/.holyarrs-processing; do
            [ ! -d "$d" ] || sudo rmdir "$d" 2>/dev/null || note "Older copies of your files, set aside by HolyArrs, are still in: $d"
        done
    done <<< "$folders"
    # Its downloads folder, if nothing is in it. rmdir never takes a full one.
    if [ "${save##*/}" = "HolyArrs downloads" ] && [ -d "$save" ]; then
        rmdir "$save" 2>/dev/null || note "What was downloaded is still in: $save"
    fi
    sudo rm -rf "$UNIT" "$UNIT.d" "$BRIDGE_UNIT" "$APP" "$DATA"
    sudo systemctl daemon-reload
    sudo systemctl reset-failed holyarrs.service holyarrs-moonfin.service 2>/dev/null || true

    local left=""
    for f in "$UNIT" "$BRIDGE_UNIT" "$APP" "$DATA" "$jf/plugins/HolyArrs tab"; do if sudo test -e "$f"; then left="$left $f"; fi; done
    if curl -s -o /dev/null -m 3 http://127.0.0.1:6262/holyarrs/readyz; then left="$left (HolyArrs still answers)"; fi
    [ -z "$left" ] || die "Not everything went away. Copy this to Claude:$left"
    say "HolyArrs, its tab and the Moonfin part are gone. Your movies, shows and downloads are where they were."
}

# Where a running Jellyfin was told to keep its data, if it was told.
jf_told() {
    local d
    d=$(sudo cat "/proc/$1/cmdline" | tr '\0' '\n' | awk 'n {print; exit} /^(--datadir|-d)$/ {n=1} sub(/^--datadir=/, "") {print; exit}')
    [ -n "$d" ] || d=$(sudo cat "/proc/$1/environ" | tr '\0' '\n' | sed -n 's/^JELLYFIN_DATA_DIR=//p' | head -1)
    printf '%s' "$d"
}

# All in one function, so that a download cut short runs nothing.
main() {
[ "$(id -u)" -ne 0 ] || die "Run this as yourself, without sudo. It asks for your password when it needs it."
[ "$(uname -m)" = x86_64 ] || die "This is made for ordinary PCs (x86_64)."
for t in curl python3 sha256sum tar systemctl sudo pgrep setsid; do command -v "$t" >/dev/null || die "$t is missing. Install it and run this again."; done

# ---------------------------------------------------------------- Jellyfin
jf_kind=""
if systemctl cat jellyfin.service >/dev/null 2>&1; then jf_kind=system; fi
# With both there, the store's counts unless the system's is the one running.
if [ -d "$HOME/.var/app/$JF" ] && flatpak info "$JF" >/dev/null 2>&1 && ! systemctl is-active -q jellyfin.service; then
    jf_kind=store
    if systemctl --user is-active -q jellyfin.service 2>/dev/null; then jf_kind=service; fi
fi
if [ "${1:-}" = "--remove" ]; then remove; return; fi
if [ -z "$jf_kind" ]; then
    if flatpak info "$JF" >/dev/null 2>&1; then die "Jellyfin Server hasn't been opened yet. Open it once, finish its setup in the browser, then run this again. Nothing was changed."; fi
    die "Jellyfin's server wasn't found on this computer, so nothing was changed. Tell Claude how you installed Jellyfin."
fi
sudo -v || die "This needs your password to go on. Nothing was changed."
jf_start || die "Jellyfin doesn't start on this computer, so nothing was changed. Tell Claude."
ver=""
for _ in $(seq 60); do
    ver=$(curl -fsS -m 5 http://127.0.0.1:8096/System/Info/Public 2>/dev/null | python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(d.get("Version") or d["version"])' 2>/dev/null) && break
    sleep 1
done
case "$ver" in
    12.*)    dll=jellyfin-12.dll;    sum=$TAB_SUM_12 ;;
    10.11.*) dll=jellyfin-10.11.dll; sum=$TAB_SUM_1011 ;;
    "") die "Jellyfin didn't answer at http://localhost:8096, so nothing was changed. Tell Claude." ;;
    *) die "Your Jellyfin is version $ver, and the tab needs 10.11 or 12. Update your computer and run this again. Nothing was changed." ;;
esac
jf=""; pid=0; logs="sudo journalctl -u jellyfin -n 40"
if [ "$jf_kind" = system ]; then pid=$(systemctl show -p MainPID --value jellyfin.service); else jf="$HOME/.var/app/$JF/data/jellyfin"; logs="tail -n 40 $HOME/.var/app/$JF/data/jellyfin/log/log_*.log"; fi
if [ "${pid:-0}" -gt 0 ]; then
    jf=$(jf_told "$pid")
fi
jf="${jf:-/var/lib/jellyfin}"
sudo test -d "$jf/root/default" || die "Jellyfin's libraries weren't found in $jf. Open Jellyfin once and finish its setup, then run this again."
jf_user=$(sudo stat -c %U:%G "$jf")

work=$(mktemp -d)
# shellcheck disable=SC2064
trap "rm -rf '$work'" EXIT

flatpak info "$QB" >/dev/null 2>&1 || die "The qBittorrent store app isn't installed, so nothing was changed. Install it, open it once, and run this again."

# Jellyfin's own movie and show folders become HolyArrs's.
# shellcheck disable=SC2024  # the list is meant to be ours
sudo python3 -I - "$jf/root/default" > "$work/folders" <<'PY'
import glob, os, sys
import xml.etree.ElementTree as ET
for lib in sorted(glob.glob(glob.escape(sys.argv[1]) + "/*/")):
    kind = "movie" if glob.glob(glob.escape(lib) + "movies.collection") else "show" if glob.glob(glob.escape(lib) + "tvshows.collection") else None
    options = os.path.join(lib, "options.xml")
    if kind and os.path.exists(options):
        for p in ET.parse(options).iterfind(".//PathInfos/MediaPathInfo/Path"):
            if p.text and os.path.isdir(p.text):
                print(kind, os.path.normpath(p.text), sep="\t")
PY
[ -s "$work/folders" ] || die "Jellyfin has no movie or show library yet, or its drive isn't connected. Add one in Jellyfin (Dashboard, Libraries), then run this again. Nothing was changed."

say "Found Jellyfin, qBittorrent and these folders:"
while IFS=$'\t' read -r kind folder; do note "$folder ($kind""s)"; done < "$work/folders"

# New films are saved there as you.
while IFS=$'\t' read -r _ folder; do
    [ -w "$folder" ] && continue
    sudo setfacl -m "u:$USER:rwx,d:u:$USER:rwx" "$folder" 2>/dev/null || true
    [ -w "$folder" ] || die "You aren't allowed to save files in $folder, and that couldn't be changed. Nothing else was changed. Tell Claude."
done < "$work/folders"

# Everything is written below these. Asked now, before anything is changed.
for d in "${APP%/*}" "${DATA%/*}" "${UNIT%/*}" "$jf"; do
    probe=$(sudo mktemp -p "$d" .holyarrs.XXXXXX 2>/dev/null) || die "$d can't be written to on this computer, so nothing was changed. Tell Claude."
    sudo rm -f "$probe"
done

# ---------------------------------------------------------------- HolyArrs
fresh=1; sudo test -e "$DATA/.set-up" && fresh=0
if [ "$fresh" = 1 ]; then
    if curl -s -o /dev/null -m 3 http://127.0.0.1:6262/ && ! systemctl is-active -q holyarrs.service; then
        die "Something else on this computer already uses HolyArrs's port (6262). Is HolyArrs running in Docker? Stop it and run this again. Nothing was changed."
    fi
    say "Make up a password for HolyArrs (at least 8 characters)."
    note "Your name there will be: $USER"
    while :; do
        read -rsp "  Password: " pass < /dev/tty; echo
        [ "${#pass}" -ge 8 ] || { note "That's shorter than 8 characters."; continue; }
        read -rsp "  Once more: " again < /dev/tty; echo
        [ "$pass" = "$again" ] && break
        note "Those two weren't the same."
    done
    (umask 077; printf '%s' "$pass" > "$work/owner")
    unset pass again
fi

has_moonbase=$(sudo find "$jf/plugins" -mindepth 2 -maxdepth 2 -name Moonfin.Server.dll 2>/dev/null || true)
say "Downloading HolyArrs $VERSION, the tab and what Moonfin needs"
name="holyarrs_${VERSION}_linux_amd64"
curl -fL --progress-bar -o "$work/h.tar.gz" "$RELEASES/$VERSION/$name.tar.gz"
echo "$HOLYARRS_SUM  $work/h.tar.gz" | sha256sum -c --quiet || die "The HolyArrs download isn't the file it should be. Nothing was changed."
tar -xzf "$work/h.tar.gz" -C "$work"
curl -fsSL -o "$work/tab.dll" "$HERE/built/$dll"
echo "$sum  $work/tab.dll" | sha256sum -c --quiet || die "The tab's download isn't the file it should be. Nothing was changed."
curl -fsSL -o "$work/bridge" "$HERE/built/moonfin-holyarrs"
echo "$BRIDGE_SUM  $work/bridge" | sha256sum -c --quiet || die "One of the downloads isn't the file it should be. Nothing was changed."
if [ -z "$has_moonbase" ]; then
    curl -fL --progress-bar -o "$work/moonbase.zip" "$MOONBASE_FROM/$MOONBASE/Moonfin.Server-$MOONBASE.0.zip"
    echo "$MOONBASE_SUM  $work/moonbase.zip" | sha256sum -c --quiet || die "The Moonfin download isn't the file it should be. Nothing was changed."
fi

# ---------------------------------------------------------------- qBittorrent
if [ "$fresh" = 1 ]; then
    if qb_open; then
        say "Close qBittorrent now: its menu File, then Exit."
        note "(The window's X can leave it running.) This goes on by itself once it's closed."
        while qb_open; do sleep 1; done
    fi
    # Its remote control, for this computer only, with a password nobody has to know.
    mkdir -p "$(dirname "$QB_CONF")"
    # Kept from the first run: after one that was cut short, this isn't theirs any more.
    first_time=1; [ ! -e "$QB_CONF.before-holyarrs" ] || first_time=0
    [ "$first_time" = 0 ] || [ ! -e "$QB_CONF" ] || cp -p "$QB_CONF" "$QB_CONF.before-holyarrs"
    python3 -I - "$QB_CONF" "$work" "$HOME" <<'PY'
import base64, hashlib, os, re, secrets, socket, sys
conf, work, home = sys.argv[1:]
text = open(conf, encoding="utf-8").read() if os.path.exists(conf) else ""
lines = text.splitlines()

def find(section, key):
    now = None
    for i, l in enumerate(lines):
        if l.startswith("["):
            now = l.strip()
        elif now == f"[{section}]" and l.split("=", 1)[0] == key:
            return i
def get(section, key, default=""):
    i = find(section, key)
    return default if i is None else lines[i].split("=", 1)[1]
def put(section, key, value):
    i = find(section, key)
    if i is not None:
        lines[i] = f"{key}={value}"
        return
    if f"[{section}]" not in lines:
        lines.extend(([""] if lines else []) + [f"[{section}]"])
    lines.insert(lines.index(f"[{section}]") + 1, f"{key}={value}")

P = "Preferences"
on = get(P, r"WebUI\Enabled") == "true"
port = int(get(P, r"WebUI\Port", "8080")) if on else 0
if not port:
    # A port nothing else is on: 8080 is everybody's favourite.
    for port in (18080, 18081, 18082, 18083):
        with socket.socket() as s:
            if s.connect_ex(("127.0.0.1", port)):
                break
    put(P, r"WebUI\Port", port)
    put(P, r"WebUI\Address", "127.0.0.1")
    put(P, r"WebUI\Enabled", "true")
    put(P, r"WebUI\HTTPS\Enabled", "false")
    put(P, r"WebUI\UseUPnP", "false")
user = get(P, r"WebUI\Username").strip('"') or "admin"
word = secrets.token_urlsafe(24)
salt = os.urandom(16)
key = hashlib.pbkdf2_hmac("sha512", word.encode(), salt, 100000, 64)
put(P, r"WebUI\Username", user)
put(P, r"WebUI\Password_PBKDF2", '"@ByteArray(%s:%s)"' % (base64.b64encode(salt).decode(), base64.b64encode(key).decode()))
with open(conf + ".new", "w", encoding="utf-8", opener=lambda p, fl: os.open(p, fl, 0o600)) as f:
    f.write("\n".join(lines) + "\n")
os.replace(conf + ".new", conf)

# Where it saves, as it is written there (Qt escapes letters outside ASCII).
save = get("BitTorrent", r"Session\DefaultSavePath") or get(P, r"Downloads\SavePath") or os.path.join(home, "Downloads")
save = re.sub(r"\\x([0-9a-fA-F]{1,4})", lambda m: chr(int(m[1], 16)), save.strip('"'))
bound = get("BitTorrent", r"Session\Interface") or get("BitTorrent", r"Session\InterfaceAddress")
for name, value in (("port", port), ("user", user), ("word", word), ("save", os.path.normpath(save)), ("bound", bound), ("on", "1" if on else "")):
    with open(os.path.join(work, name), "w", opener=lambda p, fl: os.open(p, fl, 0o600)) as f:
        f.write(str(value))
PY
    [ -z "$(cat "$work/on")" ] || [ "$first_time" = 0 ] || note "qBittorrent's remote control was on already. It got a new password; the old settings are in $QB_CONF.before-holyarrs"

    # Its own folder, beside the first movie or show folder: on the same drive
    # a film is only kept once, not twice, and it doesn't get mixed up with
    # what qBittorrent's usual folder holds.
    save="$(dirname "$(head -1 "$work/folders" | cut -f2)")/HolyArrs downloads"
    mkdir -p "$save" 2>/dev/null || sudo install -d -o "$USER" -g "$(id -gn)" "$save" 2>/dev/null || true
    if [ ! -w "$save" ]; then save=$(cat "$work/save"); mkdir -p "$save"; fi
    note "Downloads for HolyArrs go to: $save"
    may=$(flatpak info --show-permissions "$QB" | grep -E '^filesystems=' || true)
    if ! grep -qE '(=|;)host(;|$)' <<< "$may"; then
        flatpak override --user --filesystem="$save" "$QB"
    fi

    python3 -I - "$work" "$save" > "$work/setup.yaml" <<'PY'
import json, sys
work, save = sys.argv[1:]
read = lambda n: open(f"{work}/{n}").read()
folders = [l.split("\t", 1) for l in read("folders").splitlines()]
# JSON is YAML too, and needs no care with odd folder names.
print(json.dumps({
    "version": 1,
    "library_folders": [{"path": p, "kind": k} for k, p in folders],
    "downloaders": [{
        "name": "qBittorrent", "kind": "qbittorrent", "url": f"http://127.0.0.1:{read('port')}",
        "username": read("user"), "secret": {"from_file": "/var/lib/holyarrs/first-run/word"}, "allow_local_network": True,
        # The usual folder as well: a torrent added by hand in HolyArrs lands there.
        "path_map": [{"theirs": p, "ours": p} for p in dict.fromkeys([save, read("save")])],
    }],
    "finish_setup": True,
}, indent=1))
PY
fi

# ---------------------------------------------------------------- the service
say "Setting it up"
sudo systemctl stop holyarrs.service 2>/dev/null || true
sudo install -d "$APP"
sudo install -m755 "$work/$name/holyarrs" "$APP/holyarrs"
sudo install -d -m700 -o "$USER" -g "$(id -gn)" "$DATA"

if [ "$fresh" = 1 ]; then
    host=$(uname -n)
    # It runs as you, so that it may save where you may, but it has no
    # business with browsers, keys and other apps' data.
    hide=""
    for d in .ssh .gnupg .config .local .cache .var .mozilla .zen .thunderbird .claude; do
        case "$save/$(cut -f2 "$work/folders" | tr '\n' '/')" in *"$HOME/$d/"*) ;; *) hide="$hide \"-$HOME/$d\"" ;; esac
    done
    check=on; [ -z "$(cat "$work/bound")" ] || check=off
    sudo tee "$UNIT" >/dev/null <<EOF
[Unit]
Description=HolyArrs, the tab in Jellyfin
After=network-online.target
Wants=network-online.target
$(cut -f2 "$work/folders" | while read -r f; do printf 'RequiresMountsFor="%s"\n' "${f//%/%%}"; done | sort -u | sed 's/^RequiresMountsFor=/WantsMountsFor=/')

[Service]
User=$USER
Environment=HOLYARRS_ADDR=127.0.0.1:6262
Environment=HOLYARRS_URL_BASE=/holyarrs
Environment=HOLYARRS_TRUSTED_PROXIES=127.0.0.1
Environment=HOLYARRS_ALLOWED_HOSTS=$host,$host.local
Environment="HOLYARRS_SAVE_PATH=${save//%/%%}"
# Off when qBittorrent is tied to a VPN: these checks wouldn't go through it.
Environment=HOLYARRS_TRACKER_CHECK=$check
ExecStart=$APP/holyarrs -config $DATA
Restart=always
RestartSec=3
NoNewPrivileges=yes
ProtectSystem=full
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes
InaccessiblePaths=$hide

[Install]
WantedBy=multi-user.target
EOF
    sudo install -d -m700 -o "$USER" -g "$(id -gn)" "$DATA/first-run"
    for f in owner word setup.yaml; do sudo install -m600 -o "$USER" -g "$(id -gn)" "$work/$f" "$DATA/first-run/$f"; done
    sudo install -d "$UNIT.d"
    sudo tee "$FIRST" >/dev/null <<EOF
[Service]
Environment="HOLYARRS_OWNER_NAME=$USER"
Environment=HOLYARRS_OWNER_PASSWORD_FILE=$DATA/first-run/owner
Environment=HOLYARRS_CONFIG_FILE=$DATA/first-run/setup.yaml
EOF
    # Opened now, so that HolyArrs finds it there.
    setsid -f flatpak run "$QB" >/dev/null 2>&1 < /dev/null || true
    port=$(cat "$work/port")
    for _ in $(seq 30); do curl -s -o /dev/null -m 2 "http://127.0.0.1:$port/" && break; sleep 1; done
fi

wait_for() { for _ in $(seq 60); do curl -fs -o /dev/null -m 3 "$1" && return 0; sleep 1; done; return 1; }
since=$(date '+%Y-%m-%d %H:%M:%S')
sudo systemctl daemon-reload
sudo systemctl enable -q holyarrs.service
sudo systemctl restart holyarrs.service
if ! wait_for "$URL/readyz"; then
    sudo journalctl -u holyarrs.service --since "$since" --no-pager -o cat | tail -15
    die "HolyArrs didn't start. Copy the lines above to Claude."
fi
if [ "$fresh" = 1 ]; then
    # Once only: from here on, what is changed in HolyArrs stays changed.
    log=$(sudo journalctl -u holyarrs.service --since "$since" --no-pager -o cat | grep -i 'config file:' || true)
    sudo rm -rf "$UNIT.d" "$DATA/first-run"
    sudo touch "$DATA/.set-up"
    sudo systemctl daemon-reload
    sudo systemctl restart holyarrs.service
    wait_for "$URL/readyz" || die "HolyArrs didn't start again. Copy this to Claude."
    if ! grep -q ', 0 failed' <<< "$log"; then printf '%s\n' "$log"; note "HolyArrs didn't take all of that. Copy the lines above to Claude."; fi
fi

# ---------------------------------------------------------------- Moonfin
# It keeps nothing and may touch nothing: it only passes requests on.
sudo systemctl stop holyarrs-moonfin.service 2>/dev/null || true
sudo install -m755 "$work/bridge" "$APP/moonfin-holyarrs"
sudo tee "$BRIDGE_UNIT" >/dev/null <<EOF
[Unit]
Description=Passes requests from Moonfin to HolyArrs
After=holyarrs.service

[Service]
DynamicUser=yes
Environment=LISTEN=${BRIDGE#http://}
Environment=HOLYARRS_URL=$URL
ExecStart=$APP/moonfin-holyarrs
Restart=always
RestartSec=3
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
CapabilityBoundingSet=
IPAddressDeny=any
IPAddressAllow=localhost

[Install]
WantedBy=multi-user.target
EOF
sudo systemctl daemon-reload
sudo systemctl enable -q holyarrs-moonfin.service
sudo systemctl start holyarrs-moonfin.service
wait_for "$BRIDGE/api/v1/status" || die "The part for Moonfin didn't start. Copy this to Claude, with what this prints: sudo journalctl -u holyarrs-moonfin -n 20"

# ---------------------------------------------------------------- the tab
sudo install -d -o "${jf_user%:*}" -g "${jf_user#*:}" "$jf/plugins" "$jf/plugins/HolyArrs tab"
sudo install -m644 -o "${jf_user%:*}" -g "${jf_user#*:}" "$work/tab.dll" "$jf/plugins/HolyArrs tab/Jellyfin.Plugin.HolyArrsTab.dll"
jf_stop
if [ -z "$has_moonbase" ]; then
    dir="Moonbase_$MOONBASE.0"
    python3 -I - "$work/moonbase.zip" "$work/$dir" "$MOONBASE" <<'PY'
import json, sys, zipfile
src, to, version = sys.argv[1:]
zipfile.ZipFile(src).extractall(to)
# What Jellyfin writes itself when it installs a plugin.
with open(to + "/meta.json", "w") as f:
    json.dump({"category": "General", "changelog": "", "description": "Moonfin's server plugin", "guid": "8c5d0e91-4f2a-4b6d-9e3f-1a7c8d9e0f2b",
               "name": "Moonbase", "overview": "", "owner": "Moonfin", "targetAbi": "10.10.0.0", "timestamp": "2026-12-01T00:00:00Z",
               "version": version + ".0", "status": "Active", "autoUpdate": True, "assemblies": []}, f)
PY
    sudo cp -r "$work/$dir" "$jf/plugins/$dir"
    sudo chown -R "$jf_user" "$jf/plugins/$dir"
    sudo touch "$DATA/.moonbase"
fi
moonbase on
# Jellyfin only shows a new film right away if it watches the folder for it.
while IFS= read -r -d '' lib; do
    sudo sed -i 's|<EnableRealtimeMonitor>false<|<EnableRealtimeMonitor>true<|' "$(dirname "$lib")/options.xml"
done < <(sudo find "$jf/root/default" -mindepth 2 -maxdepth 2 \( -name movies.collection -o -name tvshows.collection \) -print0)
jf_start
if ! wait_for http://127.0.0.1:8096/holyarrs-tab.js; then
    die "Jellyfin started without the tab. Copy this to Claude, with the end of its newest log: $logs"
fi
# Signed out, Moonbase answers 401; without Moonbase it would be 404.
code=$(curl -s -o /dev/null -m 10 -w '%{http_code}' http://127.0.0.1:8096/Moonfin/Seerr/Status || true)
[ "$code" = 401 ] || note "Moonfin's part didn't load in Jellyfin ($code). The tab works; tell Claude about Moonfin."

say "Done. Open Jellyfin and choose HolyArrs, beside Home and Favorites:"
note "http://localhost:8096"
note "Sign in there as $USER with the password you made up."
[ "$jf_kind" != store ] || note "Jellyfin Server is running now. After a restart of the computer, open it yourself, as before."
say "To ask for films and shows in Moonfin, on the TV:"
note "1. Close Moonfin completely and open it again."
note "2. Settings, Integrations, Moonbase Plugin: turn on Enable Plugin."
note "3. Settings, Integrations, HolyArrs, Local Account: sign in as $USER with that same password."
}
main "$@"
