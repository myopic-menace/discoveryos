# The offline Rust kit

Local AI can make desktop apps in Rust without internet once its Rust kit is
on the computer (Settings › Tools › Rust kit). Nothing of it is fetched until
the person presses Get, and Remove takes all of it away.

## What is in it and where it comes from

| Part | From | In the kit |
| --- | --- | --- |
| Rust's compiler, cargo, standard library, clippy, rustfmt, documentation | static.rust-lang.org | `rust/` |
| A C compiler, linker and pkg-config, which linking a Rust program needs | the Arch Linux Archive | `cc/` |
| The starter COSMIC app, the source of every crate it needs and some more | a release of this repository, `rust-kit-N` | `starter/`, `vendor/` |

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
   starter) and its `Cargo.lock`, and raise `VERSION` in the last commit.
2. Push. The workflow `Rust kit` packs it and puts it in the release
   `rust-kit-N`. Its log has the checksum and size.
3. Put those in `localai_kit.rs`, with Rust's own checksums from
   `https://static.rust-lang.org/dist/channel-rust-VERSION.toml`.

`bash tools/make-rust-kit.sh out` packs it on your own computer.
