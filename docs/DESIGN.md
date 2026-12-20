# Design: the Skyglass look

Every DiscoveryOS window, page and message uses **Skyglass** (5.114), and so
does anything new. Skyglass is one look shared with its sister apps (Lumen, Folio, Prism):
a dark sky with a soft glow behind it, frosted glass for everything that
sits on it, and the aurora (mint into blue into violet) on the one thing a
screen is about: its headline, its main button, its hero ring. This page is
the short version for contributors; the colours and widget styles themselves
live in code, in one place each.

| Where | The one place it lives |
| --- | --- |
| Our own apps (Ground Control, the installer, Local AI, the permission and Android windows) | `crates/discovery-installer/src/style.rs` |
| The desktop (COSMIC theme and panel) | `/etc/skel/.config/cosmic`, made with `tools/make-skyglass-theme.sh` (never edit the generated theme files) |
| GTK 4 apps on accounts without COSMIC's GNOME theming | `data/theme/skyglass-gtk.css` |
| COSMIC Terminal | `/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1` |
| Colours in the terminal (`discovery` output, progress, flourishes) | `crates/discovery-core/src/flair.rs` |
| Zen's accent | `/usr/share/discovery/zen/discovery.js` (and `zen::ACCENTS`) |
| The default wallpaper (Aurora, unchanged), and Afterglow to pick | `/usr/share/backgrounds/discovery/` |
| The website | `docs/index.html` (`:root` variables, not yet moved to Skyglass) |

A new screen uses only the colours, fonts and styles from those places. If
one is missing, add it there, never as a local colour.

## The colours

| Name | Hex | Use |
| --- | --- | --- |
| Sky | `#050814`, top `#080C1C` | The night behind everything |
| Glow | blue `#3C5AFF` at 22% top left, violet `#825AFF` at 18% bottom right | Behind the glass, never behind text |
| Text | `#FFFFFF` | Everything you read |
| Muted | `#C6CFE6` | Second lines, labels |
| Ink | `#04101F` | Text on the aurora |
| Mint, blue, violet | `#35E0A6`, `#6FA8FF`, `#A98BFF` | The aurora, in that order |
| Soft mint | `#9FE8D2` | Icons on glass, the screen's kicker |
| Status | good `#7FEBC6`, near `#9CC3FF`, problem `#FFA9C4` | Only for status |
| Light violet | `#CBB9FF` | The focused window's edge on the desktop |

## The rules

1. **Sky and glass.** Windows are dark glass (`style::glass`), cards a
   lighter glass (`style::card_glass`) with a white edge at about 14%.
   iced has no backdrop blur, so the glass is worked out over the sky as
   opaque colours: the GPU blends in linear light, where white at a few
   percent reads as grey.
2. **The aurora marks the one thing.** The screen headline is drawn in the
   aurora (`style::aurora_title`, Sora 700); the main button is filled with
   it, ink text (`style::primary`); the hero ring is an aurora arc with an
   open gap and a moon riding round it (`gc_art::HealthRing`, 7 px). One of
   each per screen. Others are glass pills (`style::plain`).
3. **One colour for "on" and "current".** Skyglass blue `#6FA8FF`: switches,
   focused fields, the picked row. The current page in a side bar is a
   raised glass pill with a hairline edge. COSMIC takes a single colour for
   its accent and the panel's current-app marker, so the desktop uses this
   blue there; the focused window's edge is light violet `#CBB9FF`
   (the palette's violet mixed with white, as `#A98BFF`
   was too dark on the wallpaper).
4. **Status colours mean status.** Mint is good, done; rose is a problem;
   the notice colour `#E9D29C` is rare. Never for decoration.
5. **Type.** Sora 600 and 700 for headlines, card titles and numbers;
   Inter for everything else. Title Case on headings and buttons only;
   sentences stay sentence case. Kickers are small spaced caps
   (`style::kicker`), never a sentence. The wordmark alone is Space Grotesk.
   All of them are inside the apps and in `/usr/share/fonts/discovery`.
6. **Few words.** "Up to date · 5.114", not a sentence about it.
7. **Shapes.** 14 for cards and fields, pills for buttons and chips, 28 for
   sheets. Checkboxes are rounded squares (aurora when ticked).
8. **The desktop.** One floating dock: a pill 12 px above the bottom edge,
   only as wide as what it holds (`expand_to_edges: false`), frosted at
   65%. Windows frosted, 14 px corners. The Aurora photo stays the default
   wallpaper.
9. **Every scrollable** uses `style::scroll`. Every checkbox `style::tick`.
10. **Motion** is 200 ms, rises and fades, and stops when animations are off.
    The ring's moon is the one thing that keeps moving.
11. **Contrast.** All text at 4.5:1 or better, on both wallpapers.
12. **Phones too.** Every screen and every mock-up must read well at 380 px.

## The screens

- **Ground Control, Home:** the date as a kicker, the greeting in the
  aurora, a hero card with the health ring, an Up Next card with an aurora
  edge when an update waits ("Restart"), then four tiles.
- **Installer:** steps down the left side (done steps are aurora ticks, the
  current one white), the Install choice inside an aurora edge, and while
  installing a progress ring beside what is happening. Narrow windows keep
  the top bar and a thin progress bar.

## Earlier looks

`discovery look northlight` puts the 5.101 to 5.113 Northlight look back on
the desktop (its files stay as shipped in
`/usr/share/discovery/look/northlight`), `discovery look frostline` the 5.96
to 5.100 Frostline look, and `discovery look classic` the Noctilucent one
before them. `discovery look skyglass` comes back. Accounts that still had
Northlight as shipped moved to Skyglass once, at their first sign-in on
5.114; colours or a panel the person had changed were left alone.
