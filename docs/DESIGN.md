# Design: the Moonglass look

Every DiscoveryOS window, page and message uses **Moonglass** (5.115), and so
does anything new. Moonglass is one look shared with its sister apps (Lumen,
Folio, Prism): a dark night sky with faint orbit rings, stars and two slow
moons, frosted satin glass for everything that sits on it, and the palette's
three colours on the one thing a screen is about: its headline, its main
button, its hero ring. It follows Skyglass (5.114). This page is the short
version for contributors; the colours and widget styles themselves live in
code, in one place each.

| Where | The one place it lives |
| --- | --- |
| Our own apps (Ground Control, the installer, Local AI, the permission and Android windows) | `crates/discovery-installer/src/style.rs` (colours, glass, widget styles) and `fx.rs` (sky, motion, effects) |
| The desktop (COSMIC theme and panel), one folder per palette | `/usr/share/discovery/look/{selenite,moonstone,holo}`, made with `tools/make-moonglass-theme.sh` (never edit the generated theme files); Selenite is also copied to `/etc/skel/.config/cosmic` |
| GTK 4 apps on accounts without COSMIC's GNOME theming | `data/theme/moonglass-<palette>-gtk.css` |
| COSMIC Terminal | the "Moonglass" scheme in each look folder and in `/etc/skel/.config/cosmic/com.system76.CosmicTerm/v1` |
| Colours in the terminal (`discovery` output, progress, flourishes) | `crates/discovery-core/src/flair.rs` (Selenite) |
| Zen's accent | `/usr/share/discovery/zen/discovery.js` (and `zen::ACCENTS`, `zen::follow_palette`) |
| Wallpapers: Aurora stays the default; Moonglass (the standard's night sky, `tools/make-moonglass-wallpaper.py`) and the others to pick | `/usr/share/backgrounds/discovery/` |
| The website | `docs/index.html` (`:root` variables, not yet moved to Moonglass) |

A new screen uses only the colours, fonts and styles from those places. If
one is missing, add it there, never as a local colour.

## The palettes

Three palettes, same shapes and motion. Selenite is the default; the person
picks one in Ground Control › Personalization › Palette, or with
`discovery look selenite|moonstone|holo`. Our apps read the pick from the
desktop's theme accent (`look::palette`).

| Token | Selenite | Moonstone | Holo | Use |
| --- | --- | --- | --- | --- |
| Colour 1 (a1) | `#BDF5EE` | `#D8E8FF` | `#9FFFE6` | Start of the gradient |
| Colour 2 (a2) | `#B4C0FF` | `#A9C4FF` | `#C3B5FF` | "On" and "current", COSMIC's accent, the panel marker |
| Colour 3 (a3) | `#E3C2F2` | `#C9B8FF` | `#FFC2E6` | End of the gradient, the focused window's edge |
| Soft | `#D6F6F2` | `#DCE7FF` | `#CFFFF2` | Icons on glass, the kicker, links |
| Ink | `#0B0E1C` | `#0A1020` | `#0D0B18` | Text on the gradient |

Shared by all three: sky `#06070D` (top `#0A0D16`), text `#FFFFFF`, muted
`#C6CDE0`, status good `#9FFFE6`, near `#C3D4FF`, problem `#FFB0C8`. The
standard has no warning colour; the notice colour `#E9D29C` stays for the
rare warning.

## The rules

1. **Sky and satin glass.** Behind everything is the sky (`fx::backdrop`):
   two soft glows, orbit rings every 120 px from the top-right corner,
   quiet stars, two moons and the odd comet. Cards are frosted satin
   (`style::card_glass`): a sheen from 13% to 3% at 150°, a 21% edge and a
   hairline 6 px inside (`fx::lined`). iced has no backdrop blur, so the
   glass is worked out over the sky as opaque colours, and every alpha goes
   through `style::ice` because the GPU blends in linear light.
2. **The gradient marks the one thing.** The screen headline is drawn in the
   palette's three colours (`style::aurora_title`, Bai Jamjuree 600); the
   main button is filled with them, ink text (`style::primary`), with a
   shimmer passing over; the hero ring is a gradient arc with an open gap
   and a moon riding round it (`gc_art::HealthRing`, 7 px). One of each per
   screen. Others are glass pills (`style::plain`).
3. **One colour for "on" and "current"**: the palette's colour 2. The
   current page in a side bar is a glass pill that slides to the new page
   (`fx::slider`). COSMIC takes a single colour for its accent and the
   panel's current-app marker, so the desktop uses colour 2 there; the
   focused window's edge is colour 3.
4. **Status colours mean status.** Never for decoration.
5. **Type.** Bai Jamjuree only: 600 for headlines, card titles and numbers,
   400 and 500 for the rest. Title Case on headings and buttons only;
   sentences stay sentence case. Kickers are small spaced caps
   (`style::kicker`, drawn as a picture because Bai Jamjuree has no hair
   space). The wordmark alone is Space Grotesk, and a tiny Inter subset
   draws ● ○ ✓ ✗ that Bai Jamjuree lacks. All of them are inside the apps;
   Bai Jamjuree is also in `/usr/share/fonts/discovery` for the desktop.
6. **Few words.** "Up to date · 5.115", not a sentence about it.
7. **Shapes.** 22 for cards, fields and windows, pills for buttons and
   chips, 34 for sheets, 9 for checkboxes (gradient when ticked).
8. **The desktop.** One floating dock: a pill 12 px above the bottom edge,
   only as wide as what it holds, frosted. The Aurora photo stays the
   default wallpaper (Ev's pick); the Moonglass night sky is there to pick.
9. **Motion.** One curve, `cubic-bezier(.45,.05,.25,1)`. A page's blocks
   rise 34 px into place over 1.1 s, 0.06 s apart (`fx::Rise`, movement
   only: iced cannot fade a block). The side bar pill slides in 0.7 s. A
   pick sends a spark (a 14 px glow, 0.7 s). Glare crosses the cards once
   as a page opens. Only the main button shimmers (every 3.2 s); picked
   chips and bars keep the gradient still. The moons, comets, twinkle,
   ring, shimmer and glare run only while the window has focus, on a clock
   that stops without it (nothing jumps on return), and not at all on
   computers with two cores or fewer.
   **Frames (5.118).** iced redraws the whole window for any movement, so a
   window is redrawn only as often as what is on it needs: 10 a second for
   the twinkle, 20 while a moon or Home's ring is in view, 30 while a comet,
   shimmer or glare passes, the tour at 30. Drawings that move work out the
   time as they are drawn and ask for their next frame (`fx::frame_in`); a
   page is never rebuilt to animate. Still canvas drawings keep their
   shapes (`fx::Kept`). A resized window's sky is drawn on a helper thread
   while the old one stretches.
10. **Reduced motion.** When animations are off (COSMIC/GNOME
    `enable-animations`, `discovery flair` off, or `DISCOVERY_ANIMATIONS=off`)
    nothing moves: the sky is a still picture and pages appear in place.
11. **Every scrollable** uses `style::scroll`. Every checkbox `style::tick`.
12. **Contrast.** All text at 4.5:1 or better.

## The screens

- **Ground Control, Home:** the date as a kicker, the greeting in the
  gradient, a hero card with the health ring, an Up Next card with a
  gradient edge when an update waits ("Restart"), then four tiles.
  Personalization has the Palette cards.
- **Installer:** steps down the left side (done steps are gradient ticks,
  the current one white), the Install choice inside a gradient edge, and
  while installing a progress ring beside what is happening. Narrow windows
  keep the top bar and a thin progress bar.

## Earlier looks

`discovery look skyglass` puts the 5.114 Skyglass look back on the desktop
(its files stay as shipped in `/usr/share/discovery/look/skyglass`),
`discovery look northlight` the 5.101 to 5.113 Northlight look,
`discovery look frostline` the 5.96 to 5.100 Frostline look, and
`discovery look classic` the Noctilucent one before them. `discovery look
selenite` (or `moonglass`) comes back. Accounts that still had Skyglass as
shipped moved to Moonglass Selenite once, at their first sign-in on 5.115;
colours or a panel the person had changed were left alone. Our own apps
always use Moonglass.
