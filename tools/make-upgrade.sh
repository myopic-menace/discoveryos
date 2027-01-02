#!/usr/bin/env bash
# Makes the upgrade file that brings a computer already running DiscoveryOS
# up to this build, without reinstalling:
#
#     cargo build --release
#     bash tools/make-upgrade.sh
#
# The result is out/discovery-upgrade-buildN.tar.gz. On the other computer:
# download it, then run 'discovery upgrade' (build 4 and later).
#
# What goes in: Discovery's programs, everything under /usr that the ISO
# adds, and only the /etc files listed in tools/upgrade-etc.txt (new or
# deliberately changed settings files), so settings someone changed by hand
# are left alone.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${DISCOVERY_BIN:-$HERE/target/release}"
OUT="$HERE/out"
BUILD="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$HERE/data/release.json" | head -n1)"
NAME="discovery-upgrade-build$BUILD"

for b in discovery discovery-installer ground-control local-ai; do
    [ -x "$BIN/$b" ] || { echo "Compile first: cargo build --release ($BIN/$b is missing)"; exit 1; }
done
[ -f "$HERE/data/guide.html" ] || { echo "data/guide.html is missing (bash tools/make-guide-html.sh GUIDE.md)"; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
files="$work/files"
mkdir -p "$files" "$work/$NAME"

# Everything under /usr the ISO adds, and its symbolic links.
cp -a "$HERE/iso/airootfs/usr" "$files/"
while IFS= read -r line; do
    case "$line" in ""|"#"*) continue ;; esac
    link="${line%% -> *}"; target="${line##* -> }"
    case "$link" in usr/*|/usr/*) ;; *) continue ;; esac
    mkdir -p "$(dirname "$files/${link#/}")"
    ln -sfn "$target" "$files/${link#/}"
done < "$HERE/iso/links.txt"
# New or changed settings files only.
while IFS= read -r f; do
    case "$f" in ""|"#"*) continue ;; esac
    # Files only installed systems have live under usr/share/discovery/target.
    from="$HERE/iso/airootfs/$f"
    [ -f "$from" ] || from="$HERE/iso/airootfs/usr/share/discovery/target/$f"
    # sudo's own settings files are kept unreadable to others, as sudo likes them.
    case "$f" in etc/sudoers.d/*) mode=440 ;; *) mode=644 ;; esac
    install -Dm"$mode" "$from" "$files/$f"
done < "$HERE/tools/upgrade-etc.txt"

install -Dm755 "$BIN/discovery" "$files/usr/bin/discovery"
install -Dm755 "$BIN/discovery-installer" "$files/usr/bin/discovery-installer"
install -Dm755 "$BIN/ground-control" "$files/usr/bin/ground-control"
install -Dm755 "$BIN/local-ai" "$files/usr/bin/local-ai"
install -Dm644 "$HERE/data/catalog.json" "$files/usr/share/discovery/catalog.json"
# The public half of the release key: 'discovery upgrade' checks builds from GitHub with it.
if [ -f "$HERE/keys/discovery-os.pub" ]; then
    install -Dm644 "$HERE/keys/discovery-os.pub" "$files/usr/share/discovery/discovery-os.pub"
fi
install -Dm644 "$HERE/data/guide.html" "$files/usr/share/doc/discovery/guide.html"
sed "0,/\"version\": \"\([^\"]*\)\",/s//\"version\": \"\1\", \"built\": \"$(date -u +%Y.%m.%d)\",/" "$HERE/data/release.json" > "$files/usr/share/discovery/release.json"
chmod 755 "$files"/usr/lib/pop-launcher/plugins/discovery-ask/discovery-ask "$files"/usr/lib/discovery/bin/* "$files"/usr/lib/NetworkManager/dispatcher.d/50-discovery-setup "$files"/usr/lib/systemd/system-sleep/discovery-power "$files"/usr/lib/systemd/system-sleep/discovery-mice-wake "$files"/usr/lib/systemd/system-sleep/discovery-lid "$files/usr/share/discovery/target/etc/initcpio/post/discovery-publish"

# Only files and links, owned by root, so existing folders keep their owners and modes.
(cd "$files" && find . \( -type f -o -type l \) | sed 's|^\./||' | sort > "$work/list")
tar --owner=0 --group=0 --numeric-owner --no-recursion -cf "$work/$NAME/overlay.tar" -C "$files" -T "$work/list"
install -m755 "$HERE/tools/upgrade.sh" "$work/$NAME/upgrade.sh"
cat > "$work/$NAME/README.txt" <<EOF
DiscoveryOS: upgrade to build $BUILD without reinstalling.

Leave this file in Downloads and run, in a terminal:

    discovery upgrade

It checks the computer, says what will change, and asks before starting.
Restart when it says Done. The build you run now stays in the startup menu
to go back to ('sudo discovery back').
EOF
(cd "$work/$NAME" && sha256sum overlay.tar upgrade.sh > SHA256SUMS)
mkdir -p "$OUT"
tar --owner=0 --group=0 --numeric-owner -czf "$OUT/$NAME.tar.gz" -C "$work" "$NAME"
echo "Wrote out/$NAME.tar.gz ($(du -h "$OUT/$NAME.tar.gz" | cut -f1), $(wc -l < "$work/list") files)"
