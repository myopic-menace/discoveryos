# vendor

Three crates of iced 0.13 are kept here with small fixes. The copies can go
when the apps move to iced 0.14, which has the first two (check the third).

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

`iced_winit` is a copy of iced_winit 0.13.0 from crates.io with one change in
`src/program.rs` (marked "Discovery OS"): once the moment it waited for has
come, the event loop goes back to waiting for something to happen. An app that
stays running after its last window closed (Local AI, while it uses the
computer or answers unseen) used a whole processor core until then.

Nothing in the first two changes what computers with working graphics drivers draw: they
use the GPU renderer (iced_wgpu), which is not vendored.
