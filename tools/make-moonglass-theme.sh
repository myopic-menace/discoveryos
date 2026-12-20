#!/bin/bash
# Builds the Moonglass COSMIC theme (5.115) in its three palettes, Selenite
# (the default), Moonstone and Holo, from the Selenite builder files in
# iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2:
# for each palette the computed theme, the copy that `discovery look` gives
# (usr/share/discovery/look/<palette>) with the panel, terminal and GTK
# colours, and data/theme/Moonglass-<Palette>.ron for COSMIC Settings'
# import. New accounts get Selenite (/etc/skel).
# Needs Rust and network access to GitHub (libcosmic). Run from anywhere.
#
# The Skyglass (5.114), Northlight (5.101 to 5.113) and Frostline (5.96 to
# 5.100) files in usr/share/discovery/look/ are kept as they were shipped,
# for 'discovery look skyglass', 'northlight' and 'frostline': this script
# never touches them. Skyglass was made by make-skyglass-theme.sh, as 5.114
# shipped it.
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
SKEL="$HERE/iso/airootfs/etc/skel/.config/cosmic"
LOOKS="$HERE/iso/airootfs/usr/share/discovery/look"
GEN="${TMPDIR:-/tmp}/cosmic-theme-gen"
cargo build --release --quiet --manifest-path "$HERE/tools/cosmic-theme-gen/Cargo.toml" --target-dir "$GEN"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# id Name sky-top container secondary neutral-tint text-tint accent(a2) window-edge(a3) a1 soft extra-accent
PALETTES=(
    "selenite Selenite #0A0D16 #161A28 #1E2232 #1E2234 #F5F7FF #B4C0FF #E3C2F2 #BDF5EE #D6F6F2 #FFC2E6"
    "moonstone Moonstone #0A0E18 #141A2A #1C2234 #1C2438 #F4F7FF #A9C4FF #C9B8FF #D8E8FF #DCE7FF #E3C2F2"
    "holo Holo #0B0C14 #181A26 #202230 #222232 #F7F5FF #C3B5FF #FFC2E6 #9FFFE6 #CFFFF2 #E3C2F2"
)
# Status colours are the same in every palette: good, close, behind.
OK="#9FFFE6"; NEAR="#C3D4FF"; LOW="#FFB0C8"; NOTE="#E9D29C"

some() { printf 'Some("%sFF")' "$1"; }

for row in "${PALETTES[@]}"; do
    read -r id name sky box box2 tint text a2 a3 a1 soft extra <<<"$row"
    b="$work/$id/cosmic/com.system76.CosmicTheme.Dark.Builder/v2"
    mkdir -p "$b"
    cp -r "$SKEL/com.system76.CosmicTheme.Dark.Builder/v2/." "$b/"
    some "$sky" >"$b/bg_color"
    some "$box" >"$b/primary_container_bg"
    some "$box2" >"$b/secondary_container_bg"
    some "$tint" >"$b/neutral_tint"
    some "$text" >"$b/text_tint"
    some "$a2" >"$b/accent"
    some "$a3" >"$b/window_hint"
    some "$OK" >"$b/success"
    some "$NOTE" >"$b/warning"
    some "$LOW" >"$b/destructive"
    # COSMIC Settings' accent swatches: the palette first, then status.
    sed -i -E \
        -e "s/name: \"[^\"]*\"/name: \"Moonglass $name\"/" \
        -e "s/accent_blue: \"#[0-9A-F]{8}\"/accent_blue: \"${a2}FF\"/" \
        -e "s/accent_indigo: \"#[0-9A-F]{8}\"/accent_indigo: \"${NEAR}FF\"/" \
        -e "s/accent_purple: \"#[0-9A-F]{8}\"/accent_purple: \"${a3}FF\"/" \
        -e "s/accent_pink: \"#[0-9A-F]{8}\"/accent_pink: \"${extra}FF\"/" \
        -e "s/accent_red: \"#[0-9A-F]{8}\"/accent_red: \"${LOW}FF\"/" \
        -e "s/accent_yellow: \"#[0-9A-F]{8}\"/accent_yellow: \"${NOTE}FF\"/" \
        -e "s/accent_green: \"#[0-9A-F]{8}\"/accent_green: \"${a1}FF\"/" \
        -e "s/accent_warm_grey: \"#[0-9A-F]{8}\"/accent_warm_grey: \"${soft}FF\"/" \
        "$b/palette"
    XDG_CONFIG_HOME="$work/$id" "$GEN/release/cosmic-theme-gen" "$HERE/data/theme/Moonglass-$name.ron"
    t="$work/$id/cosmic/com.system76.CosmicTheme.Dark/v2"
    # The icon theme is DiscoveryOS's own setting, not the builder's.
    cp "$SKEL/com.system76.CosmicTheme.Dark/v2/icon_theme" "$t/icon_theme"

    share="$LOOKS/$id"
    rm -rf "$share"
    mkdir -p "$share/com.system76.CosmicTheme.Dark" "$share/com.system76.CosmicTheme.Dark.Builder" "$share/com.system76.CosmicPanel.Panel/v1"
    cp -r "$t" "$share/com.system76.CosmicTheme.Dark/"
    cp -r "$b" "$share/com.system76.CosmicTheme.Dark.Builder/"
    for k in anchor_gap margin border_radius_override border_width opacity expand_to_edges; do
        cp "$SKEL/com.system76.CosmicPanel.Panel/v1/$k" "$share/com.system76.CosmicPanel.Panel/v1/"
    done

    # COSMIC Terminal: the palette's colours, named Moonglass in each.
    term="$share/config/cosmic/com.system76.CosmicTerm/v1"
    mkdir -p "$term"
    cat >"$term/color_schemes_dark" <<EOF
{
    1: (
        name: "Moonglass",
        foreground: "$text",
        cursor: "$a2",
        bright_foreground: "#FFFFFF",
        dim_foreground: "#C6CDE0",
        normal: (
            black: "#10131D",
            red: "$LOW",
            green: "$OK",
            yellow: "$NOTE",
            blue: "$a2",
            magenta: "$a3",
            cyan: "$a1",
            white: "#C6CDE0",
        ),
        bright: (
            black: "#8C93A8",
            red: "#FFCCDB",
            green: "#CCFFF2",
            yellow: "#F2E2BC",
            blue: "$NEAR",
            magenta: "$extra",
            cyan: "$soft",
            white: "#FFFFFF",
        ),
        dim: (
            black: "#06070D",
            red: "#A8707F",
            green: "#62A893",
            yellow: "#A2926C",
            blue: "#6E78A8",
            magenta: "#9A7FA6",
            cyan: "#78A39E",
            white: "#868B9C",
        ),
    ),
}
EOF
    printf '"Moonglass"' >"$term/syntax_theme_dark"

    # GTK 4 and libadwaita apps, for accounts without COSMIC's own
    # GNOME-apps theming. Only in dark mode, so a light desktop keeps light apps.
    css="$HERE/data/theme/moonglass-$id-gtk.css"
    cat >"$css" <<EOF
/* DiscoveryOS: the Moonglass look, $name palette, for GTK 4 and libadwaita
   apps (5.115). Given to accounts that don't have COSMIC's "Apply current
   theme to GNOME apps" on (new installs have it on, and COSMIC then writes
   its own). Only in dark mode, so a light desktop keeps light apps.
   \`discovery look classic\` removes this file while it is still as shipped;
   edit it freely and DiscoveryOS leaves it alone. */
@media (prefers-color-scheme: dark) {
  :root {
    --accent-color: $a2;
    --accent-bg-color: $a2;
    --accent-fg-color: #0B0E1C;
    --destructive-color: $LOW;
    --destructive-bg-color: #4E3040;
    --destructive-fg-color: #FFFFFF;
    --success-color: $OK;
    --success-bg-color: #1F4A44;
    --success-fg-color: #FFFFFF;
    --warning-color: $NOTE;
    --warning-bg-color: #4F4A3E;
    --warning-fg-color: #FFFFFF;
    --error-color: $LOW;
    --error-bg-color: #4E3040;
    --error-fg-color: #FFFFFF;
    --window-bg-color: $sky;
    --window-fg-color: #FFFFFF;
    --view-bg-color: $sky;
    --view-fg-color: #FFFFFF;
    --headerbar-bg-color: $box;
    --headerbar-fg-color: #FFFFFF;
    --headerbar-border-color: rgba(255, 255, 255, 0.21);
    --headerbar-backdrop-color: $sky;
    --headerbar-shade-color: rgba(0, 0, 0, 0.45);
    --headerbar-darker-shade-color: rgba(0, 0, 0, 0.55);
    --sidebar-bg-color: #090B14;
    --sidebar-fg-color: #FFFFFF;
    --sidebar-backdrop-color: #090B14;
    --sidebar-border-color: rgba(255, 255, 255, 0.12);
    --sidebar-shade-color: rgba(0, 0, 0, 0.30);
    --secondary-sidebar-bg-color: $sky;
    --secondary-sidebar-fg-color: #FFFFFF;
    --secondary-sidebar-backdrop-color: $sky;
    --secondary-sidebar-border-color: rgba(255, 255, 255, 0.12);
    --secondary-sidebar-shade-color: rgba(0, 0, 0, 0.30);
    --card-bg-color: rgba(255, 255, 255, 0.06);
    --card-fg-color: #FFFFFF;
    --card-shade-color: rgba(0, 0, 0, 0.30);
    --dialog-bg-color: $box;
    --dialog-fg-color: #FFFFFF;
    --popover-bg-color: $box;
    --popover-fg-color: #FFFFFF;
    --popover-shade-color: rgba(0, 0, 0, 0.45);
    --thumbnail-bg-color: $box;
    --thumbnail-fg-color: #FFFFFF;
    --shade-color: rgba(0, 0, 0, 0.45);
    --scrollbar-outline-color: rgba(0, 0, 0, 0.55);
  }
}
EOF
    mkdir -p "$share/config/gtk-4.0"
    cp "$css" "$share/config/gtk-4.0/gtk.css"

    if [ "$id" = selenite ]; then
        # New accounts: Selenite.
        cp -r "$b/." "$SKEL/com.system76.CosmicTheme.Dark.Builder/v2/"
        rm -rf "$SKEL/com.system76.CosmicTheme.Dark/v2"
        cp -r "$t" "$SKEL/com.system76.CosmicTheme.Dark/"
        cp "$term/color_schemes_dark" "$term/syntax_theme_dark" "$HERE/iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1/"
    fi
done
echo "Moonglass theme rebuilt: Selenite, Moonstone, Holo."
