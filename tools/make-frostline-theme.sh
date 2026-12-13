#!/bin/bash
# Rebuilds the Frostline COSMIC theme after a change to the builder files in
# iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2:
# the computed theme next to it, the copy that upgraded accounts get
# (usr/share/discovery/look/frostline) and data/theme/Frostline.ron.
# Needs Rust and network access to GitHub (libcosmic). Run from anywhere.
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
SKEL="$HERE/iso/airootfs/etc/skel/.config/cosmic"
SHARE="$HERE/iso/airootfs/usr/share/discovery/look/frostline"
cargo build --release --quiet --manifest-path "$HERE/tools/cosmic-theme-gen/Cargo.toml" --target-dir "${TMPDIR:-/tmp}/cosmic-theme-gen"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/cosmic"
cp -r "$SKEL/com.system76.CosmicTheme.Dark.Builder" "$work/cosmic/"
XDG_CONFIG_HOME="$work" "${TMPDIR:-/tmp}/cosmic-theme-gen/release/cosmic-theme-gen" "$HERE/data/theme/Frostline.ron"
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
echo "Frostline theme rebuilt."
