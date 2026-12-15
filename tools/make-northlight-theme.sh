#!/bin/bash
# Rebuilds the Northlight COSMIC theme (5.101) after a change to the builder files in
# iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2:
# the computed theme next to it, the copy that upgraded accounts get
# (usr/share/discovery/look/northlight) and data/theme/Northlight.ron.
# Needs Rust and network access to GitHub (libcosmic). Run from anywhere.
#
# The Frostline files in usr/share/discovery/look/frostline (5.96 to 5.100)
# are kept as they were shipped, for 'discovery look frostline': this script
# never touches them.
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
SKEL="$HERE/iso/airootfs/etc/skel/.config/cosmic"
SHARE="$HERE/iso/airootfs/usr/share/discovery/look/northlight"
cargo build --release --quiet --manifest-path "$HERE/tools/cosmic-theme-gen/Cargo.toml" --target-dir "${TMPDIR:-/tmp}/cosmic-theme-gen"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/cosmic"
cp -r "$SKEL/com.system76.CosmicTheme.Dark.Builder" "$work/cosmic/"
XDG_CONFIG_HOME="$work" "${TMPDIR:-/tmp}/cosmic-theme-gen/release/cosmic-theme-gen" "$HERE/data/theme/Northlight.ron"
# The icon theme is DiscoveryOS's own setting, not the builder's.
cp "$SKEL/com.system76.CosmicTheme.Dark/v2/icon_theme" "$work/cosmic/com.system76.CosmicTheme.Dark/v2/icon_theme"
rm -rf "$SKEL/com.system76.CosmicTheme.Dark/v2"
cp -r "$work/cosmic/com.system76.CosmicTheme.Dark/v2" "$SKEL/com.system76.CosmicTheme.Dark/"
rm -rf "$SHARE"
mkdir -p "$SHARE/com.system76.CosmicTheme.Dark" "$SHARE/com.system76.CosmicTheme.Dark.Builder" "$SHARE/com.system76.CosmicPanel.Panel/v1"
cp -r "$SKEL/com.system76.CosmicTheme.Dark/v2" "$SHARE/com.system76.CosmicTheme.Dark/"
cp -r "$SKEL/com.system76.CosmicTheme.Dark.Builder/v2" "$SHARE/com.system76.CosmicTheme.Dark.Builder/"
for k in anchor_gap margin border_radius_override border_width opacity; do
    cp "$SKEL/com.system76.CosmicPanel.Panel/v1/$k" "$SHARE/com.system76.CosmicPanel.Panel/v1/"
done
# The apps that follow the look through their own files: COSMIC Terminal
# (originals in /etc/skel/.config) and GTK 4 for accounts without COSMIC's
# own GNOME-apps theming (original in data/theme).
for f in cosmic/com.system76.CosmicTerm/v1/color_schemes_dark cosmic/com.system76.CosmicTerm/v1/syntax_theme_dark; do
    mkdir -p "$(dirname "$SHARE/config/$f")"
    cp "$HERE/iso/airootfs/etc/skel/.config/$f" "$SHARE/config/$f"
done
mkdir -p "$SHARE/config/gtk-4.0"
cp "$HERE/data/theme/northlight-gtk.css" "$SHARE/config/gtk-4.0/gtk.css"
echo "Northlight theme rebuilt."
