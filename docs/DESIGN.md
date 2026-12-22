# Design: the Duskfall look

Every DiscoveryOS window, page and message uses **Duskfall 2.0** (5.121),
and so does anything new. Duskfall is one look shared with its sister apps
(Lumen, Folio, Prism): art behind the opening screen with frosted glass
over it, softly raised surfaces on a still dusk fade everywhere else, one
sweep of colour for the one thing a screen is about, and calm motion that
only answers what the person does. It follows Moonglass (5.115). This page
is the short version for contributors; the colours and widget styles
themselves live in code, in one place each.

| Where | The one place it lives |
| --- | --- |
| Our own apps (Ground Control, the installer, Local AI, the permission and Android windows) | `crates/discovery-installer/src/style.rs` (colours, surfaces, widget styles) `fx.rs` (backdrop, raised layers, motion) and `art.rs` (the art, frosted glass, the glass outline) |
| The desktop (COSMIC theme and panel) | `/usr/share/discovery/look/duskfall`, made with `tools/make-duskfall-theme.sh` (never edit the generated theme files); also copied to `/etc/skel/.config/cosmic` |
| GTK 4 apps on accounts without COSMIC's GNOME theming | `data/theme/duskfall-gtk.css` |
| COSMIC Terminal | the "Duskfall" scheme in the look folder and in `/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1` |
| Colours in the terminal (`discovery` output, progress, flourishes) | `crates/discovery-core/src/flair.rs` |
| Zen's accent | `/usr/share/discovery/zen/discovery.js` (and `zen::PALETTE_ACCENTS`, `zen::follow_palette`) |
| Wallpapers: Aurora stays the default (Ev's pick) | `/usr/share/backgrounds/discovery/` |
| The website | `docs/index.html` (`:root` variables, not yet moved to Duskfall) |

A new screen uses only the colours, fonts and styles from those places. If
one is missing, add it there, never as a local colour.

## Tokens

| Token | Value | Use |
| --- | --- | --- |
| Backdrop | `#04091A` → `#141F38` at 55% → `#000103`, top to bottom | Behind everything, still |
| Sunrise | a planet's edge lit `#5CE6D6` → `#788FFF` → `#C280FA`, left to right, with the sun coming up on the right | Ground Control's Home only |
| Frosted glass | art blurred by 20, `#090D1B` at 46%, a 145° sheen, the outline | Cards on Home |
| Outline glass | a wash of the three accents over `#090D1B`, the outline | Ground Control's side bar |
| Raised surface | `#050810` at 38% over the fade (no blur in iced) | Cards |
| Text / muted | `#F4F6FA` / `#AEB6CC`; muted is `#CBD3E8` on glass, `#DDE4F6` on the art | |
| Ink | `#060A14` | Text on the gradient |
| Gradient | `#BAF8F0` → `#B4C0FF` at 55% → `#E4C0F4` | The main button, the hero mark, a picked chip |
| Soft | `#D6F6F2` | Icons, links |
| Good / close / problem | `#9FFFE6` / `#C3D4FF` / `#FFB0C8` | Status only. There is no amber: a warning uses "close" |

## The rules

1. **Art in two places.** Ground Control's Home has Sunrise
   behind it (`art::on_art`, 5.123): stars, and the sun coming up over the
   edge of a planet. It is DiscoveryOS's own, Ev's pick over the standard's
   fan of petals. It is still, covers a window of any shape, goes to black
   down the window and scrolls with the page. Only the date, the greeting, the
   ring with its words and the last line sit straight on it. Cards
   (`art::surface`) are frosted glass there and raised on every other page.
   The tiles rest at the bottom of the window (`fx::Rise::rest_at_the_bottom`)
   so the planet stays in view. iced has no blur, so the glass is worked out
   once per card from a small blurred copy (`assets/space/sunrise-blur.png`).
   `tools/make-sunrise.py` draws both pictures.
   The installer has Star Path behind every step (`star_path.rs`, 5.123, Ev's
   pick): the same planet at night, with a bright star that travels along its
   edge as the install goes on and lights the edge behind it. When it is done
   the sun comes up, on the picture Home opens with. On pages of choices the
   planet sinks to the bottom and dims. The star moves only on the way to its
   next place, and not at all with reduced motion. Cards there are nearly
   solid (`style::on_scene`), as nothing behind them is blurred. No other
   window or page has art.
2. **Still backdrop, raised surfaces.** The backdrop (`fx::backdrop`) is the
   three-stop fade, dithered so it never bands, and nothing else: no stars,
   moons, glows or outlines outside Home and the installer. A raised surface (`style::card_glass` plus
   `fx::lined`) has the standard's layers: an upper light, a cast shadow, a
   contact shadow, a 145° sheen and light/dark inner edges. Every alpha goes
   through `style::ice` (white) or `style::shade` (black) because the GPU
   blends in linear light.
3. **The gradient marks the one thing.** The main button is filled with it,
   ink text, with a soft glow under it (`fx::glow`, because iced cannot cast
   a shadow from a gradient). Others are quiet buttons (`style::plain`).
4. **One colour for "on" and "current"**: the gradient's middle. The current
   page in Ground Control's side bar has its icon and label in colour 1 and a
   3 by 20 gradient bar that slides to the new page (`fx::slider`).
5. **Status colours mean status.** Never for decoration.
6. **Type.** Jost only: 300 for big numbers, 400 for titles and body, 500
   and 600 for labels. Headings, kickers, card titles and buttons are
   uppercase and tracked 0.16em, using "Jost Tracked", a copy of Jost with
   the spacing built in (iced has no letter spacing). Sentences stay
   sentence case. A tiny Inter subset draws ● ○ ✓ ✗.
7. **Few words.**
8. **Shapes.** 22 for cards and sheets, 12 for buttons, fields, chips, tiles
   and side bar rows, 7 for checkboxes, circles for icon buttons and icon
   badges (`style::badge`). Cards are 20 apart with 20 inside. Icons are bold
   lines: 2.1 on a 24 grid, round ends, no fill. Buttons are 44 to 48 px tall.
9. **Motion.** One curve, `cubic-bezier(.45,.05,.25,1)`. A page's blocks
   rise 24 px into place over 0.9 s, 0.065 s apart, at most 0.325 s late
   (`fx::Rise`). The side bar's marker keeps one length and slides in
   0.32 s on `cubic-bezier(.3,.7,.2,1)`. A pressed main
   button swells to 1.045 over 0.16 s and settles (`fx::pop`). One thing
   moves by itself, Ev's pick over the standard: the moon riding round Home's
   ring in its open gap, one turn every 14 s (`gc_art::HealthRing`), only
   while the window has the focus. Nothing else: no shimmer, flash or ripple.
   A page is never rebuilt to animate, and still drawings keep their shapes
   (`fx::Kept`).
10. **Reduced motion.** When animations are off (COSMIC/GNOME
   `enable-animations`, `discovery flair` off, or `DISCOVERY_ANIMATIONS=off`)
   everything appears in place.
11. **Every scrollable** uses `style::scroll`. Every checkbox `style::tick`.
12. **Contrast.** All text at 4.5:1 or better.

## The desktop

COSMIC takes one accent: Duskfall's periwinkle `#B4C0FF` (the panel marker
and toggles); the focused window's edge is lilac `#E4C0F4`. Windows have the
standard's corners (7/12/22), Jost is the interface font, and the panel
floats 14 px from the edge with 22 corners and a thin outline (2.0's Outline
Glass, in the one colour COSMIC draws it).

## Earlier looks

`discovery look selenite|moonstone|holo` (or `moonglass`) puts the 5.115
Moonglass palettes back on the desktop, `discovery look skyglass` the 5.114
look, `discovery look northlight`, `frostline` and `classic` the older ones.
`discovery look duskfall` comes back. Accounts that still had a Moonglass
palette as shipped moved to Duskfall once, at their first sign-in on 5.120;
colours or a panel the person had changed were left alone. Our own apps
always use Duskfall.
