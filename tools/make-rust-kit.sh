#!/usr/bin/env bash
# Packs the offline Rust kit's crates and starter app into one file:
#
#   bash tools/make-rust-kit.sh OUT-FOLDER
#
# It holds data/rust-kit (the starter, the kit's cc and pkg-config), every
# crate they need as source, kit.json and LICENSES.md. The same input gives
# the same file, byte for byte. The Rust tools, their docs and the C compiler
# are not in it: each computer gets those from their makers
# (crates/discovery-core/src/localai_kit.rs, docs/RUST-KIT.md).
set -euo pipefail
out="$(mkdir -p "$1" && cd "$1" && pwd)"
root="$(cd "$(dirname "$0")/.." && pwd)"
src="$root/data/rust-kit"
version="$(cat "$src/VERSION")"
rust="$(cat "$src/RUST")"
[ "$(rustc --version | cut -d' ' -f2)" = "$rust" ] || { echo "Pack it with Rust $rust (this is $(rustc --version))" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
kit="$work/kit"
mkdir -p "$kit"

cp -r "$src" "$work/src"
(cd "$work/src" && cargo vendor --locked --versioned-dirs "$kit/vendor" >"$work/config.toml" 2>/dev/null)
(cd "$work/src" && cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu >"$work/meta.json" 2>/dev/null)
python3 -I "$root/tools/pack-rust-kit.py" "$work/meta.json" "$kit/vendor" "$kit" "$version" "$rust"

# Cargo's settings: every crate comes from the kit. The folder is named from
# the settings' own place, so the kit works wherever it is put.
mkdir -p "$kit/cargo"
{
    sed 's|^directory = .*|directory = "vendor"|' "$work/config.toml"
    printf '\n[net]\noffline = true\n\n[target.x86_64-unknown-linux-gnu]\nlinker = "cc"\n'
} >"$kit/cargo/config.toml"

# The starter stands on its own: its lock file holds only its own crates.
cp -r "$src/bin" "$kit/bin"
# Lines that start with "# " in the examples are only there to compile them.
awk '/^```/ { code = !code } !(code && /^# /)' "$src/HOWTO.md" >"$kit/HOWTO.md"
cp -r "$src/starter" "$kit/starter"
printf '\n[workspace]\n' >>"$kit/starter/Cargo.toml"
cp "$src/Cargo.lock" "$kit/starter/Cargo.lock"
(cd "$kit/starter" && CARGO_HOME="$kit/cargo" CARGO_NET_OFFLINE=true cargo metadata --offline --format-version 1 >/dev/null 2>"$work/said") || { cat "$work/said" >&2; exit 1; }
find "$kit/cargo" -mindepth 1 ! -name config.toml -delete

# One moment for every file, long past: cargo then never thinks one changed.
file="$out/discovery-rust-kit-$version.tar.zst"
tar -C "$kit" --sort=name --mtime='2020-01-01 00:00:00Z' --owner=0 --group=0 --numeric-owner --format=gnu -cf - . | zstd -q -19 -T0 --long=27 -f -o "$file"
echo "$(sha256sum "$file" | cut -d' ' -f1) $(stat -c %s "$file") $(basename "$file")"
echo "unpacked: $(du -sm "$kit" | cut -f1) MB, $(find "$kit" | wc -l) files"
