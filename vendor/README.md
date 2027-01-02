# vendor

Two crates of iced 0.13 are kept here with small fixes that iced 0.14 also
has. Both copies can go when the installer moves to iced 0.14.

`iced_graphics` is a copy of iced_graphics 0.13.0 from crates.io with two
changes. In `src/damage.rs`: the comparison used to sort redraw regions now uses
`total_cmp`. Without it, the software renderer (used in virtual machines and
on computers without working graphics drivers) aborts on current Rust.
A second one is in `src/text.rs`: a text's place on the screen is worked out
with its alignment before it is cut to its clip bounds. The start of a text
aligned to the right was not redrawn when the text changed ("rosoft Office" in
the installer's list of apps).

`iced_tiny_skia` is a copy of iced_tiny_skia 0.13.0 from crates.io, the
software renderer itself, with these changes (each marked "Discovery OS" in
the source):

- `src/lib.rs` and `src/layer.rs`: a drawing's clip bounds are moved to where
  the drawing is. They were left at the window's top left corner, so every
  drawing anywhere else (icons, the health ring, charts) was skipped or
  clipped away, and a drawing that changed was not redrawn.
- `src/engine.rs` and `src/layer.rs`: a box's shadow is drawn only in the part
  of the window being redrawn, only outside the box (as the GPU renderer draws
  it), and is counted when working out what to redraw. The whole shadow used
  to be painted again, unclipped, whenever any part of its box changed, so
  cards grew darker with every change inside them.
- `src/engine.rs`: whether a text is in the part being redrawn is asked of the
  place where its alignment draws it, not of its anchor.

Nothing here changes what computers with working graphics drivers draw: they
use the GPU renderer (iced_wgpu), which is not vendored.
