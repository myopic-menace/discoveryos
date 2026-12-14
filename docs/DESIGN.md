# Design: the Frostline look

Every DiscoveryOS window, page and message uses **Frostline**, and so does
anything new. Frostline is dark slate, soft lit ice edges, and frost only
where it earns its place. This page is the short version for contributors;
the colours and widget styles themselves live in code, in one place each.

| Where | The one place it lives |
| --- | --- |
| Our own apps (Ground Control, the installer, Local AI, the permission and Android windows) | `crates/discovery-installer/src/style.rs` |
| The desktop (COSMIC theme and panel) | `/etc/skel/.config/cosmic`, made with `tools/make-frostline-theme.sh` (never edit the generated theme files) |
| GTK 4 apps on accounts without COSMIC's GNOME theming | `data/theme/frostline-gtk.css` |
| COSMIC Terminal | `/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1` |
| Colours in the terminal (`discovery` output, progress, flourishes) | `crates/discovery-core/src/flair.rs` |
| The website | `docs/index.html` (`:root` variables) |

A new screen uses only the colours, fonts and styles from those places. If
one is missing, add it there, never as a local colour.

## The rules

1. **Dark slate, not black.** Page `#0F1626`, window `#151F32`, card
   `#1F2B42`, raised `#212D44`, selected `#37485C`, sunken `#172136`.
2. **A 1px ice edge on everything** (ice `#D3EFF7` at 16%, 10% for dividers
   inside a card). Shadows are navy, never black.
3. **Frost one to three things per screen**: the hero card that sums the
   screen up, switchers, floating controls. Settings, lists, dialogs and
   anything you read stay solid.
4. **One aqua button per screen** (`style::primary`), for the main action.
   Others are outline pills (`style::plain`), danger is a rose tint.
5. **Colours mean something.** Teal is good or done, rose is a problem, the
   notice colour `#E9D29C` is rare. No greens, no reds, no amber. Aqua is
   for action, never for data.
6. **Type.** Noto Sans; titles semibold with tight tracking; a kicker
   (`style::kicker`, Noto Sans Mono caps) above a card's title, never a
   sentence. The wordmark alone is Space Grotesk.
7. **Shapes.** Radii 8, 12, 16, 20, 28 and pills. Checkboxes are rounded
   squares, never circles. Tiles are dark tints (`style::TILES`) with an ice
   glyph.
8. **Every scrollable** uses `style::scroll`. Every checkbox `style::tick`.
9. **Motion** is 200 ms, rises and fades, never loops, and stops when
   animations are off.
10. **Phones too.** Every screen and every mock-up must read well at 380 px.

The full guide, with the reasoning and the parts for other apps, is
Frostline 1.0 (tokens in `frostline.tokens.json`); `discovery look classic`
keeps the old Noctilucent look available for anyone who prefers it.
