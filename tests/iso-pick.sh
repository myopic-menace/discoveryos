#!/usr/bin/env bash
# Checks that build.sh takes the ISO its own run made, whatever else is in the
# out folder and whatever the clock says. It runs the very lines of build.sh
# (the build itself needs a container and an hour), on empty stand-in files.
# The checks are single-quoted on purpose: check() evaluates them later.
# shellcheck disable=SC2016
set -euo pipefail
cd "$(dirname "$0")/.."
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
remember="$(sed -n '/^    before="\$(stat /p' build.sh)"
pick="$(sed -n '/^    for f in "\$out"\/discovery-os-\*\.iso; do$/,/^    \[ -n "\$iso" \] || fail /p' build.sh)"
if [ -z "$remember" ] || [ -z "$pick" ]; then echo "  FAIL the lines that pick the ISO were not found in build.sh"; exit 1; fi
fail() { iso="none"; }
pass=0
# NAME, what is in the folder before, what the build writes, the file expected.
check() {
    out="$T/out"; rm -rf "$out"; mkdir -p "$out"
    iso=""
    eval "$2"; eval "$remember"; eval "$3"; eval "$pick"
    if [ "${iso##*/}" = "$4" ]; then pass=$((pass + 1)); printf '  ok   %s\n' "$1"; else printf '  FAIL %s (took %s)\n' "$1" "${iso##*/}"; exit 1; fi
}
old() { : > "$out/discovery-os-$1-x86_64.iso"; touch -d "$2" "$out/discovery-os-$1-x86_64.iso"; }
new() { rm -f "$out/discovery-os-$1-x86_64.iso"; echo new > "$out/discovery-os-$1-x86_64.iso"; }

check "an empty folder" ':' 'new 2026.12.16' discovery-os-2026.12.16-x86_64.iso
check "older ISOs beside the new one" 'old 2026.12.02 2026-12-02; old 2026.12.09 2026-12-09' 'new 2026.12.16' discovery-os-2026.12.16-x86_64.iso
check "an older ISO dated in the future" 'old 2026.12.09 2036-01-01' 'new 2026.12.16' discovery-os-2026.12.16-x86_64.iso
check "a second build on the same day" 'old 2026.12.16 "1 hour ago"; old 2026.12.09 2036-01-01' 'new 2026.12.16' discovery-os-2026.12.16-x86_64.iso
check "the clock went back during the build" 'old 2026.12.09 2026-12-09' 'new 2026.12.16; touch -d "2 hours ago" "$out/discovery-os-2026.12.16-x86_64.iso"' discovery-os-2026.12.16-x86_64.iso
check "nothing new stops the build" 'old 2026.12.09 2036-01-01' ':' none
echo "$pass checks passed"
