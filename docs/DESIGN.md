# Design: the Northlight look

Every DiscoveryOS window, page and message uses **Northlight** (5.101), and so
does anything new. Northlight is blue frosted glass over a quiet night, no boxes
where space will do, and the aurora itself (teal, blue, violet) only where
something moves or fills: rings, sliders and progress. This page is the short
version for contributors; the colours and widget styles themselves live in
code, in one place each.

| Where | The one place it lives |
| --- | --- |
| Our own apps (Ground Control, the installer, Local AI, the permission and Android windows) | `crates/discovery-installer/src/style.rs` |
| The desktop (COSMIC theme and panel) | `/etc/skel/.config/cosmic`, made with `tools/make-northlight-theme.sh` (never edit the generated theme files) |
| GTK 4 apps on accounts without COSMIC's GNOME theming | `data/theme/northlight-gtk.css` |
| COSMIC Terminal | `/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1` |
| Colours in the terminal (`discovery` output, progress, flourishes) | `crates/discovery-core/src/flair.rs` |
| The default wallpaper (Aurora, unchanged), and Afterglow to pick | `/usr/share/backgrounds/discovery/` |
| The website | `docs/index.html` (`:root` variables) |

A new screen uses only the colours, fonts and styles from those places. If
one is missing, add it there, never as a local colour.

## The rules

1. **Night and glass.** The night is `#070B15`. Windows are blue frosted
   glass, softly lit from the top left: `#202B42` to `#1B243B` to `#131A2E`
   to `#0E1427` (`style::glass`). On the desktop, windows and the panel are
   frosted over the wallpaper at 65%. The side bar is part of the window,
   not a panel of its own.
2. **Open: no boxes where space will do.** Rows sit in barely-there groups
   (a lighter blue at low strength, `style::card`) with hairlines between
   them. The edge is `#ADCDFC` at 18% (9% for lines inside a group). Shadows are the night,
   deep and soft.
3. **The thick aurora only on rings, sliders and progress, in full colour.** Teal `#5EE9D4`
   into blue `#7AA7FF` into violet `#A78BFA` (`style::aurora_fill`,
   `style::meter`, `style::slide`, the rings in `gc_art.rs`): clean arcs and
   bars on a faint track, never wavy lines, never on labels, tabs, checks or
   buttons.
4. **One lit teal button per screen** (`style::primary`): a ring of the soft
   teal accent `#8DE3D4` with a close, faint glow on the glass, not a filled button. Others are hairline pills
   (`style::plain`); danger is a rose tint.
5. **The current thing is soft teal (`#8DE3D4`).** The current page has a teal icon, brighter
   words and a point of light beside it (no pill). Switches and checks that
   are on are lit teal outlines.
6. **Colours mean something.** Teal is good, done or on; rose is a problem;
   the notice colour `#E9D29C` is rare. No greens, no reds, no amber.
7. **Type.** Sora for everything you read; headings bigger and lighter, not
   bolder. Michroma's small wide caps for kickers (`style::kicker`), never a
   sentence. The wordmark alone is Space Grotesk. Both fonts are inside the
   apps and in `/usr/share/fonts/discovery`.
8. **Shapes.** Radii 8, 12, 16, 20, 24 and pills. Checkboxes are rounded
   squares, never circles. Tiles are dark aurora tints (`style::TILES`) with
   an ice glyph.
9. **Every scrollable** uses `style::scroll`. Every checkbox `style::tick`.
10. **Motion** is 200 ms, rises and fades, never loops, and stops when
    animations are off.
11. **Phones too.** Every screen and every mock-up must read well at 380 px.

`discovery look frostline` keeps the 5.96 to 5.100 Frostline
look available for the desktop (its files stay as shipped in
`/usr/share/discovery/look/frostline`), and `discovery look classic` the
Noctilucent one before it.
