# The offline Rust kit

Forge, the part of Local AI that builds apps, can make desktop apps in Rust
without internet once its Rust kit is on the computer (its card is on Forge's page in Settings;
or `discovery ai kit rust get`). Nothing of it is fetched until the person
presses Get, and Remove takes all of it away. It is about 290 MB to download
and takes about 3.7 GB.

Without internet it can't use a crate that isn't in it, a newer Rust or crate,
a system library the computer doesn't have, or build for Windows, macOS or
Android.

## What is in it and where it comes from

| Part | From | In the kit |
| --- | --- | --- |
| Rust's compiler, cargo, standard library, clippy, rustfmt, documentation | static.rust-lang.org | `rust/` |
| A C compiler, linker and pkg-config, which linking a Rust program needs | the Arch Linux Archive | `cc/` |
| The starter COSMIC app, the source of every crate it needs and some more | a release of this repository, `rust-kit-N` | `app/` |

Each file is named with its version, size and checksum in
`crates/discovery-core/src/localai_kit.rs`; one that arrives different is
thrown away. The Rust tools and the C compiler are fetched from their makers,
so this repository hands out only the crates, whose licences all allow it:
`LICENSES.md` in the kit lists them, and their texts are in it.

It lives with Local AI's other add-ons, so it goes along to the folder picked
for the models. As the last step the starter app is built once: that keeps
the crates compiled (`warm/`), and shows that the kit works.

## Making a new one

1. Change `data/rust-kit` (`RUST`, the crates in `crates/Cargo.toml`, the
   starter) and its `Cargo.lock`, and raise `VERSION` last.
2. Push. The workflow `Rust kit` packs it and, if that version isn't out
   yet, puts it in the release `rust-kit-N` for good. Its log has the checksum and size.
3. Put those in `localai_kit.rs`, with Rust's own checksums from
   `https://static.rust-lang.org/dist/channel-rust-VERSION.toml`.

`bash tools/make-rust-kit.sh out` packs it on your own computer.

The scenario `rust-kit` in `tests/vm` downloads it on a virtual computer,
cuts the internet, and builds and opens the starter and a changed app.
