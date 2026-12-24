# vendor

Three crates of iced 0.13 are kept here with small fixes. iced 0.14 has the
first two; check the third before its copy goes.

`iced_graphics` is a copy of iced_graphics 0.13.0 from crates.io with one
change in `src/damage.rs` (and the one in `src/text.rs` told below): the comparison used to sort redraw regions now uses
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
- `src/engine.rs`, `src/layer.rs` and `iced_graphics`' `src/text.rs` (5.149):
  centred words are looked for where they are, not where they are anchored,
  and a line of text that takes the turn of a drawing's in the list of what to
  draw is redrawn in its own place. Words end at the edge of their own box.
  Letters were left cut in half
  (`looks::Changes` checks this).

`iced_widget` is a copy of iced_widget 0.13.4 from crates.io with two changes
(5.149). `src/keys.rs` is new: buttons, switches, checkboxes, lists and sliders
can be reached with Tab, show a ring, and answer to Enter, Space and the arrow
keys (iced only does this for text boxes); each of those files hands its widget
to it. And in `src/text_input.rs`, clicking into the time zone box after typing a
letter such as "ã" in it could stop the installer, because the place clicked
was counted in the words shown and used in the words typed.

Nothing else here changes what computers with working graphics drivers draw: they
use the GPU renderer (iced_wgpu), which is not vendored.
