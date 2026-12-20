#!/usr/bin/env bash
# Checks the memory settings for compressed memory: iso/airootfs/usr/lib/discovery/bin/memory-tune
# The checks are single-quoted on purpose: check() evaluates them later.
# shellcheck disable=SC2016
set -euo pipefail
cd "$(dirname "$0")/.."
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
pass=0
check() { if eval "$2"; then pass=$((pass + 1)); printf '  ok   %s\n' "$1"; else printf '  FAIL %s\n' "$1"; exit 1; fi; }
printf '#!/bin/sh\necho "$@" >> "%s/sysctl.log"\n' "$T" > "$T/sysctl"; chmod 755 "$T/sysctl"
run() { rm -f "$T/sysctl.log"; DISCOVERY_SWAPS="$T/swaps" DISCOVERY_ZSWAP="$T/zswap" DISCOVERY_TEST_SYSCTL="$T/sysctl" bash iso/airootfs/usr/lib/discovery/bin/memory-tune; }
head='Filename				Type		Size		Used		Priority'

printf '%s\n/dev/zram0                              partition	8388604		0		100\n' "$head" > "$T/swaps"
echo Y > "$T/zswap"; run
check "zram the only swap: zswap is switched off (5.119)" '[ "$(cat "$T/zswap")" = N ]'
check "and the zram settings are made" 'grep -qx -- "-q -w vm.swappiness=180" "$T/sysctl.log" && grep -qx -- "-q -w vm.page-cluster=0" "$T/sysctl.log"'

echo N > "$T/zswap"; run
check "zswap already off: left as it is" '[ "$(cat "$T/zswap")" = N ] && grep -q swappiness "$T/sysctl.log"'

rm -f "$T/zswap"; run
check "a kernel without zswap: the zram settings still come" '[ ! -e "$T/zswap" ] && grep -q swappiness "$T/sysctl.log"'

printf '%s\n/dev/zram0 partition 8388604 0 100\n/swap/swapfile file 8388604 0 -2\n' "$head" > "$T/swaps"
echo Y > "$T/zswap"; run
check "a swap file on the drive as well: nothing changes, zswap included" '[ "$(cat "$T/zswap")" = Y ] && [ ! -e "$T/sysctl.log" ]'

printf '%s\n' "$head" > "$T/swaps"; run
check "no compressed memory at all: nothing changes" '[ "$(cat "$T/zswap")" = Y ] && [ ! -e "$T/sysctl.log" ]'

echo
echo "All $pass checks passed."
