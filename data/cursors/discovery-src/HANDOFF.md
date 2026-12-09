# Discovery cursor theme (Dart, Aurora colours): build hand-off

The owner picked **Dart** in **Aurora** colours on 2026-12-05: a tailless arrowhead with a notched base, filled with the logo gradient (#86DCCB → #BFD2FF → #B3A4E8) and a 1.7 px navy (#0F1626) edge. The link cursor is a small Dart with a satellite on an orbit arc (no hand). Busy is the Orbit mark turning (24 frames, 40 ms, once a second). Resize and move arrows use Dart heads. Not-allowed uses the soft red #FFA09A.

## What is in here
- `src/` : 62 SVG sources on a 32 px grid (14 states + 24 busy and 24 working frames).
- `gen-svg.js` : regenerates `src/` (node gen-svg.js src). Edit shapes or colours here, not in the SVGs.
- `hotspots.txt`, `aliases.txt`, `index.theme`
- `build-cursors.py` : renders 24/32/48/64 px (cairosvg, else rsvg-convert) with Pillow and writes the Xcursor files itself (no xcursorgen), then makes the 87 alias symlinks.
- `Discovery-cursors-prebuilt.tar.gz` (beside this zip): the built theme, `Discovery/index.theme` + `Discovery/cursors/` (16 files + symlinks). Checked by reading the Xcursor files back (preview: cursor-set-preview.png).

## Suggested integration (build thread decides the exact paths)
1. Ship the prebuilt theme in the source (for example `data/cursors/Discovery/`) so build.sh needs no new tools; keep the sources and script beside it (for example `data/cursors/discovery-src/`). Extract with `tar -xzf` so the symlinks survive.
2. Install to `/usr/share/icons/Discovery/`.
3. Make it the default for everyone:
   - `/usr/share/icons/default/index.theme` with `[Icon Theme]` / `Inherits=Discovery`
   - `/usr/lib/environment.d/60-discovery-cursor.conf`: `XCURSOR_THEME=Discovery` and `XCURSOR_SIZE=24` (COSMIC's compositor and Xwayland read these; 24 picks the 48 px images at 2x scale).
   - dconf default `org/gnome/desktop/interface cursor-theme='Discovery'` and `cursor-size=24` for GTK and Flatpak apps.
4. Upgrade for the owner's existing account (`discovery upgrade`): system files above, then for the user only if they have not chosen another cursor: set `gsettings set org.gnome.desktop.interface cursor-theme Discovery`, and if `~/.icons/default/index.theme` or `~/.local/share/icons/default/index.theme` exists and inherits Adwaita, point it at Discovery. Tell the user to log out and back in to see it.
5. Fallback: anything not drawn (zoom, alias, context-menu, cell, vertical-text) inherits Adwaita.
6. Docs in the same build (standing rule): guide (a short "Cursor" note under appearance, how to go back to Adwaita: set the theme in COSMIC Settings or `gsettings ... cursor-theme Adwaita`), data/guide.html, Roadmap (done), and add a Cursor section to knowledge/Brand/Visual-Design-Brief.md.
