#!/usr/bin/env bash
# Asks the real download places whether everything DiscoveryOS installs by
# name is still offered: every system package the catalog and the programs
# name (Arch's own lists), AUR recipes, Flathub apps, offline copies (Kiwix),
# Android app stores (F-Droid) and the files fetched from GitHub.
#
# Why: pacman refuses a whole request when one name in it is not in its
# lists. From 5.27 to 5.58 Android's set-up asked for "bindfs", which only
# the AUR has, so Android failed on every new computer and no test noticed.
# Names also go away over time; this runs weekly as well as on each push.
#
# Needs an Arch system with the internet (GitHub runs it in an Arch
# container: .github/workflows/catalog.yml). Run as root: bash tests/catalog-online.sh
# CATALOG_REPORT_ONLY=1 lists what is missing without failing.
# shellcheck disable=SC2086,SC2013
# A whole answer is always read before it is searched (grep -c, never -q): a
# search that stops at the first match closes the pipe on curl, and pipefail
# then counts a name that is there as missing.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
bad=0
miss() { echo "  MISSING: $*"; bad=$((bad + 1)); }
# One fetch, three goes: a busy server is not a missing app.
get() { curl -fsSL --retry 3 --retry-delay 5 --retry-all-errors --connect-timeout 30 --max-time 120 "$@"; }
names() { python3 -I - "$1" <<'PY'
import json, sys
c = json.load(open("data/catalog.json"))
want = sys.argv[1]
out = []
def walk(o):
    if isinstance(o, dict):
        for k, v in o.items():
            if k == "flatpak" and o.get("aur"):
                continue  # built from the AUR instead; the Flathub name only finds its icon
            if k == want:
                out.extend(v if isinstance(v, list) else [v])
            else:
                walk(v)
    elif isinstance(o, list):
        for v in o:
            walk(v)
walk(c)
print("\n".join(sorted({x for x in out if isinstance(x, str) and x})))
PY
}

echo "== system packages (Arch: core, extra, multilib)"
if ! grep -q '^\[multilib\]' /etc/pacman.conf; then
    printf '\n[multilib]\nInclude = /etc/pacman.d/mirrorlist\n' >> /etc/pacman.conf
fi
synced=0
for _ in 1 2 3; do
    if pacman -Sy --noconfirm >/dev/null 2>&1; then synced=1; break; fi
    sleep 20
done
if [ "$synced" = 0 ]; then
    echo "  the package lists could not be fetched; nothing was checked"; exit 1
fi
# The catalog, the ISO's own list, what upgrades add, and names the programs
# install when asked (keep this line in step with the code: grep '"pacman", "-S"').
in_code="keyd podman distrobox ollama-cuda ollama-vulkan lib32-nvidia-utils base-devel git sbctl polkit archlinux-keyring"
all="$(names pacman; grep -v '^#' iso/packages.x86_64; grep -v '^#' iso/airootfs/usr/share/discovery/upgrade-packages.txt 2>/dev/null; printf '%s\n' $in_code)"
n=0
for p in $(printf '%s\n' "$all" | sed 's/[[:space:]]//g' | grep -v '^$' | sort -u); do
    n=$((n + 1))
    # -Sp also accepts a group or something another package provides, as an install would.
    # A name in the lists counts even when this container's older parts clash
    # with it (systemd-ukify and the container's own systemd did, Dec 2026).
    pacman -Si "$p" >/dev/null 2>&1 || pacman -Sp --print-format '%n' "$p" >/dev/null 2>&1 || miss "package $p (not in Arch's own lists; is it only in the AUR?)"
done
echo "  $n names asked"

echo "== AUR recipes"
for p in $(names aur) bindfs; do
    get "https://aur.archlinux.org/rpc/v5/info?arg[]=$p" 2>/dev/null | grep -c '"resultcount":1' >/dev/null || miss "AUR recipe $p"
done

echo "== Flathub apps"
for id in $(names flatpak); do
    get -o /dev/null "https://flathub.org/api/v2/appstream/$id" 2>/dev/null || miss "Flathub app $id"
done

echo "== offline copies (Kiwix)"
for z in $(names run | sed -n 's/^zim://p'); do
    dir="${z%%/*}"; prefix="${z#*/}"
    get "https://download.kiwix.org/zim/$dir/" 2>/dev/null | grep -Ec "href=\"${prefix//./\\.}_[0-9]{4}-[0-9]{2}\.zim\"" >/dev/null || miss "offline copy $z"
done

echo "== Android app stores (F-Droid)"
for a in $(names run | sed -n 's/^android-app://p'); do
    # Its answer now and then comes back empty: the app's own page counts too.
    get "https://f-droid.org/api/v1/packages/$a" 2>/dev/null | grep -c 'suggestedVersionCode' >/dev/null \
        || get -o /dev/null "https://f-droid.org/en/packages/$a/" 2>/dev/null || miss "F-Droid app $a"
done

echo "== files from other places"
for u in $(grep -ohE 'https://github\.com/[^"]+\.zip' iso/airootfs/usr/lib/discovery/waydroid_script/stuff/microg.py iso/airootfs/usr/lib/discovery/waydroid_script/stuff/houdini.py iso/airootfs/usr/lib/discovery/waydroid_script/stuff/ndk.py | sort -u); do
    get -o /dev/null -r 0-0 "$u" 2>/dev/null || miss "Android add-on $u"
done
# GitHub answers only 60 nameless questions an hour from one address, and its
# own computers share theirs: there the job's read-only token goes along.
handy=$(get ${GITHUB_TOKEN:+-H "Authorization: Bearer $GITHUB_TOKEN"} -H "Accept: application/vnd.github+json" "https://api.github.com/repos/cjpais/Handy/releases/latest" 2>&1)
grep -Ec 'browser_download_url.*(amd64|x86_64)[^"]*\.AppImage"' <<<"$handy" >/dev/null || miss "Handy's AppImage (Dictation): $(tail -n 1 <<<"$handy" | cut -c1-120)"
get -o /dev/null "https://claude.ai/install.sh" 2>/dev/null || miss "Claude Code's installer"
for j in system/lineage/waydroid_x86_64/VANILLA system/lineage/waydroid_x86_64/GAPPS vendor/waydroid_x86_64/MAINLINE; do
    get "https://ota.waydro.id/$j.json" 2>/dev/null | python3 -I -c 'import json,sys; r=json.load(sys.stdin)["response"][0]; assert r["url"].startswith("https://") and len(r["id"])==64 and r["datetime"]>0 and r["filename"]' 2>/dev/null || miss "Android's image list $j"
done
get -o /dev/null "https://dl.flathub.org/repo/flathub.flatpakrepo" 2>/dev/null || miss "Flathub's address"

echo "== the big files Local AI and Dictation fetch"
python3 -I tests/pinned-online.py || bad=$((bad + 1))

if [ "$bad" -gt 0 ]; then
    echo "$bad missing. A fresh install that picks one of these cannot finish setting it up."
    [ "${CATALOG_REPORT_ONLY:-0}" = 1 ] && exit 0
    exit 1
fi
echo "ok: everything named is offered"
