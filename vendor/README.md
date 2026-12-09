# vendor

`iced_graphics` is a copy of iced_graphics 0.13.0 from crates.io with one
change in `src/damage.rs`: the comparison used to sort redraw regions now uses
`total_cmp`. Without it, the software renderer (used in virtual machines and
on computers without working graphics drivers) aborts on current Rust. iced
0.14 contains the same fix; this copy can go when the installer moves to it.
