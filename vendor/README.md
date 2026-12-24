# vendor

Three crates of iced 0.13 are kept here with small fixes. iced 0.14 has the
first two; check the third before its copy goes.

`iced_graphics` is a copy of iced_graphics 0.13.0 from crates.io with one
change in `src/damage.rs`: the comparison used to sort redraw regions now uses
`total_cmp`. Without it, the software renderer (used in virtual machines and
on computers without working graphics drivers) aborts on current Rust.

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

`iced_widget` is a copy of iced_widget 0.13.4 from crates.io with one change in
`src/text_input.rs` (5.149): clicking into the time zone box after typing a
letter such as "ã" in it could stop the installer, because the place clicked
was counted in the words shown and used in the words typed.

Nothing else here changes what computers with working graphics drivers draw: they
use the GPU renderer (iced_wgpu), which is not vendored.
