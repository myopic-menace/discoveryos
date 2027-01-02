#!/bin/bash
# Builds the Duskfall COSMIC look (5.120, 2.0 since 5.121) from the builder files in
# iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2
# with Duskfall's colours, corners and type: the computed theme, the copy that
# `discovery look duskfall` gives (usr/share/discovery/look/duskfall) with the
# panel, terminal and GTK colours, data/theme/Duskfall.ron for COSMIC
# Settings' import, and /etc/skel for new accounts.
# Needs Rust and network access to GitHub (libcosmic). Run from anywhere.
#
# Duskfall has one palette (the standard has no theme picker). The earlier
# looks in usr/share/discovery/look/ (Moonglass's selenite, moonstone and
# holo, skyglass, northlight, frostline) are kept as they were shipped; this
# script never touches them.
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
SKEL="$HERE/iso/airootfs/etc/skel/.config/cosmic"
LOOKS="$HERE/iso/airootfs/usr/share/discovery/look"
GEN="${TMPDIR:-/tmp}/cosmic-theme-gen"
cargo build --release --quiet --manifest-path "$HERE/tools/cosmic-theme-gen/Cargo.toml" --target-dir "$GEN"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Duskfall 2.0 tokens. The window is the sky's top; containers are the
# raised surface (#0A0E18) with its 7% sheen worked in, as COSMIC has no
# sheen of its own; the neutral tint is the dusk blue.
SKY="#04091A"; BOX="#131620"; BOX2="#1A1D28"; TINT="#141F38"; TEXT="#F4F6FA"; MUTED="#AEB6CC"
A1="#BAF8F0"; A2="#B4C0FF"; A3="#E4C0F4"; SOFT="#D6F6F2"; INK="#060A14"
# Status: good, close, behind. Duskfall has no warning colour: "close" stands in.
OK="#9FFFE6"; NEAR="#C3D4FF"; LOW="#FFB0C8"

some() { printf 'Some("%sFF")' "$1"; }

b="$work/cosmic/com.system76.CosmicTheme.Dark.Builder/v2"
mkdir -p "$b"
cp -r "$LOOKS/selenite/com.system76.CosmicTheme.Dark.Builder/v2/." "$b/"
some "$SKY" >"$b/bg_color"
some "$BOX" >"$b/primary_container_bg"
some "$BOX2" >"$b/secondary_container_bg"
some "$TINT" >"$b/neutral_tint"
some "$TEXT" >"$b/text_tint"
some "$A2" >"$b/accent"
some "$A3" >"$b/window_hint"
some "$OK" >"$b/success"
some "$NEAR" >"$b/warning"
some "$LOW" >"$b/destructive"
# Corners: 7 checkboxes, 12 buttons and fields, 22 cards, navigation and
# sheets; COSMIC's largest stays round.
cat >"$b/corner_radii" <<EOF
(
    radius_0: (0.0, 0.0, 0.0, 0.0),
    radius_xs: (7.0, 7.0, 7.0, 7.0),
    radius_s: (12.0, 12.0, 12.0, 12.0),
    radius_m: (22.0, 22.0, 22.0, 22.0),
    radius_l: (22.0, 22.0, 22.0, 22.0),
    radius_xl: (160.0, 160.0, 160.0, 160.0),
)
EOF
cat >"$b/font" <<EOF
(
    family: "Jost",
    weight: Normal,
    stretch: Normal,
    style: Normal,
)
EOF
# COSMIC Settings' accent swatches: Duskfall's colours, then status.
sed -i -E \
    -e "s/name: \"[^\"]*\"/name: \"Duskfall\"/" \
    -e "s/accent_blue: \"#[0-9A-F]{8}\"/accent_blue: \"${A2}FF\"/" \
    -e "s/accent_indigo: \"#[0-9A-F]{8}\"/accent_indigo: \"${NEAR}FF\"/" \
    -e "s/accent_purple: \"#[0-9A-F]{8}\"/accent_purple: \"${A3}FF\"/" \
    -e "s/accent_pink: \"#[0-9A-F]{8}\"/accent_pink: \"${LOW}FF\"/" \
    -e "s/accent_red: \"#[0-9A-F]{8}\"/accent_red: \"${LOW}FF\"/" \
    -e "s/accent_yellow: \"#[0-9A-F]{8}\"/accent_yellow: \"${NEAR}FF\"/" \
    -e "s/accent_green: \"#[0-9A-F]{8}\"/accent_green: \"${A1}FF\"/" \
    -e "s/accent_warm_grey: \"#[0-9A-F]{8}\"/accent_warm_grey: \"${SOFT}FF\"/" \
    "$b/palette"
XDG_CONFIG_HOME="$work" "$GEN/release/cosmic-theme-gen" "$HERE/data/theme/Duskfall.ron"
t="$work/cosmic/com.system76.CosmicTheme.Dark/v2"
cp "$LOOKS/selenite/com.system76.CosmicTheme.Dark/v2/icon_theme" "$t/icon_theme"

share="$LOOKS/duskfall"
rm -rf "$share"
mkdir -p "$share/com.system76.CosmicTheme.Dark" "$share/com.system76.CosmicTheme.Dark.Builder" "$share/com.system76.CosmicPanel.Panel/v1"
cp -r "$t" "$share/com.system76.CosmicTheme.Dark/"
cp -r "$b" "$share/com.system76.CosmicTheme.Dark.Builder/"
# The panel reaches the screen's edges (5.187; a floating dock before that):
# no gap, and no corners of its own, so COSMIC squares it at the edge and
# rounds it again for whoever switches the gap back on. Duskfall 2.0's Outline
# Glass stays: a thin clean outline, 72% over COSMIC's own blur.
# (COSMIC draws the outline in one colour and has no left-to-right tint.)
p="$share/com.system76.CosmicPanel.Panel/v1"
printf 'false' >"$p/anchor_gap"
printf '0' >"$p/margin"
printf 'None' >"$p/border_radius_override"
printf '1.0' >"$p/border_width"
printf '0.72' >"$p/opacity"
printf 'true' >"$p/expand_to_edges"

# COSMIC Terminal: Duskfall's colours.
term="$share/config/cosmic/com.system76.CosmicTerm/v1"
mkdir -p "$term"
cat >"$term/color_schemes_dark" <<EOF
{
    1: (
        name: "Duskfall",
        foreground: "$TEXT",
        cursor: "$A2",
        bright_foreground: "#FFFFFF",
        dim_foreground: "$MUTED",
        normal: (
            black: "#0A0E18",
            red: "$LOW",
            green: "$OK",
            yellow: "$NEAR",
            blue: "$A2",
            magenta: "$A3",
            cyan: "$A1",
            white: "$MUTED",
        ),
        bright: (
            black: "#7C849A",
            red: "#FFCCDB",
            green: "#CCFFF2",
            yellow: "#DCE6FF",
            blue: "#D2DAFF",
            magenta: "#F0DAF9",
            cyan: "$SOFT",
            white: "#FFFFFF",
        ),
        dim: (
            black: "#000103",
            red: "#A8707F",
            green: "#62A893",
            yellow: "#7E8AA8",
            blue: "#6E78A8",
            magenta: "#9A7FA6",
            cyan: "#78A39E",
            white: "#7A8196",
        ),
    ),
}
EOF
printf '"Duskfall"' >"$term/syntax_theme_dark"

# GTK 4 and libadwaita apps, for accounts without COSMIC's own GNOME-apps
# theming. Only in dark mode, so a light desktop keeps light apps.
css="$HERE/data/theme/duskfall-gtk.css"
cat >"$css" <<EOF
/* DiscoveryOS: the Duskfall look for GTK 4 and libadwaita apps (5.120).
   Given to accounts that don't have COSMIC's "Apply current theme to GNOME
   apps" on (new installs have it on, and COSMIC then writes its own). Only
   in dark mode, so a light desktop keeps light apps.
   \`discovery look classic\` removes this file while it is still as shipped;
   edit it freely and DiscoveryOS leaves it alone. */
@media (prefers-color-scheme: dark) {
  :root {
    --accent-color: $A2;
    --accent-bg-color: $A2;
    --accent-fg-color: $INK;
    --destructive-color: $LOW;
    --destructive-bg-color: #4E3040;
    --destructive-fg-color: #FFFFFF;
    --success-color: $OK;
    --success-bg-color: #1F4A44;
    --success-fg-color: #FFFFFF;
    --warning-color: $NEAR;
    --warning-bg-color: #2E3650;
    --warning-fg-color: #FFFFFF;
    --error-color: $LOW;
    --error-bg-color: #4E3040;
    --error-fg-color: #FFFFFF;
    --window-bg-color: $SKY;
    --window-fg-color: $TEXT;
    --view-bg-color: $SKY;
    --view-fg-color: $TEXT;
    --headerbar-bg-color: #0A0E18;
    --headerbar-fg-color: $TEXT;
    --headerbar-border-color: rgba(255, 255, 255, 0.10);
    --headerbar-backdrop-color: $SKY;
    --headerbar-shade-color: rgba(0, 0, 0, 0.45);
    --headerbar-darker-shade-color: rgba(0, 0, 0, 0.6);
    --sidebar-bg-color: $SKY;
    --sidebar-fg-color: $TEXT;
    --sidebar-backdrop-color: $SKY;
    --sidebar-border-color: rgba(255, 255, 255, 0.10);
    --sidebar-shade-color: rgba(0, 0, 0, 0.30);
    --secondary-sidebar-bg-color: $SKY;
    --secondary-sidebar-fg-color: $TEXT;
    --secondary-sidebar-backdrop-color: $SKY;
    --secondary-sidebar-border-color: rgba(255, 255, 255, 0.10);
    --secondary-sidebar-shade-color: rgba(0, 0, 0, 0.30);
    --card-bg-color: #0A0E18;
    --card-fg-color: $TEXT;
    --card-shade-color: rgba(0, 0, 0, 0.6);
    --dialog-bg-color: #0D111C;
    --dialog-fg-color: $TEXT;
    --popover-bg-color: #0D111C;
    --popover-fg-color: $TEXT;
    --popover-shade-color: rgba(0, 0, 0, 0.6);
    --thumbnail-bg-color: #0A0E18;
    --thumbnail-fg-color: $TEXT;
    --shade-color: rgba(0, 0, 0, 0.45);
    --scrollbar-outline-color: rgba(0, 0, 0, 0.6);
  }
}
EOF
mkdir -p "$share/config/gtk-4.0"
cp "$css" "$share/config/gtk-4.0/gtk.css"

# New accounts: Duskfall.
cp -r "$b/." "$SKEL/com.system76.CosmicTheme.Dark.Builder/v2/"
rm -rf "$SKEL/com.system76.CosmicTheme.Dark/v2"
cp -r "$t" "$SKEL/com.system76.CosmicTheme.Dark/"
for k in anchor_gap margin border_radius_override border_width opacity expand_to_edges; do
    cp "$p/$k" "$SKEL/com.system76.CosmicPanel.Panel/v1/$k"
done
cp "$term/color_schemes_dark" "$term/syntax_theme_dark" "$HERE/iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1/"
echo "Duskfall theme rebuilt."
