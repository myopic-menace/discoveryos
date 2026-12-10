#!/usr/bin/env bash
# Copies Arch's package lists, day by day, from its dated archive into a
# folder that is published as the `package-lists` branch on GitHub
# (.github/workflows/package-lists.yml runs this every day).
#
# Why: every DiscoveryOS update starts by fetching the lists of its day
# (core.db, extra.db, multilib.db, about 9 MB). The archive is one server and
# has slow days; GitHub is quick everywhere. Computers take the lists from
# the branch and fall back to the archive (crates/discovery-core/src/lists.rs).
# The files are the archive's own, byte for byte.
#
#     bash tools/package-lists.sh FOLDER
#
# FOLDER ends up holding YYYY/MM/DD/{core,extra,multilib}.db and SHA256SUMS
# for the last KEEP_DAYS (12) days the archive has, and days.txt listing them.
# Days already there are left alone; older ones are removed. A day that does
# not come down whole is left out and tried again at the next run.
set -euo pipefail

OUT="${1:?the folder to fill}"
ARCHIVE="${DISCOVERY_ARCHIVE:-https://archive.archlinux.org/repos}"
KEEP_DAYS="${KEEP_DAYS:-12}"
# One run copies for at most this long; what is left waits for the next run.
BUDGET="${BUDGET_SECS:-3000}"
STARTED="$(date +%s)"
REPOS="core extra multilib"
NOW="${DISCOVERY_TEST_NOW:-$(date -u +%s)}"
mkdir -p "$OUT"

fetch() { # URL FILE: whole or not at all; a slow archive gets its time
    curl -fsSL --retry 2 --retry-delay 20 --connect-timeout 30 --max-time 900 -o "$2" "$1"
}
# A package list is a compressed tar holding one folder per package.
looks_right() { [ "$(tar -tf "$1" 2>/dev/null | head -n 20 | grep -c '/desc$')" -ge 1 ]; }

added=0; missing=0
# Yesterday is the newest day the archive is sure to have finished.
for back in $(seq 1 "$KEEP_DAYS"); do
    day="$(date -u -d "@$((NOW - back * 86400))" +%Y/%m/%d)"
    [ -f "$OUT/$day/SHA256SUMS" ] && continue
    if [ $(($(date +%s) - STARTED)) -gt "$BUDGET" ]; then echo "out of time, left for the next run: $day"; continue; fi
    tmp="$(mktemp -d)"
    ok=1
    for r in $REPOS; do
        if ! fetch "$ARCHIVE/$day/$r/os/x86_64/$r.db" "$tmp/$r.db" || ! looks_right "$tmp/$r.db"; then ok=0; break; fi
    done
    if [ "$ok" = 1 ]; then
        mkdir -p "$OUT/$day"
        (cd "$tmp" && sha256sum core.db extra.db multilib.db > SHA256SUMS)
        # The checksums go in last: a day counts as there only with them.
        for r in $REPOS; do mv "$tmp/$r.db" "$OUT/$day/"; done
        mv "$tmp/SHA256SUMS" "$OUT/$day/"
        added=$((added + 1)); echo "added $day"
    else
        missing=$((missing + 1)); echo "not available yet: $day"
    fi
    rm -rf "$tmp"
done

# Days older than the ones kept go, and folders left empty with them.
oldest="$(date -u -d "@$((NOW - KEEP_DAYS * 86400))" +%Y/%m/%d)"
removed=0
while IFS= read -r sums; do
    day="${sums#"$OUT"/}"; day="${day%/SHA256SUMS}"
    if [[ "$day" < "$oldest" ]]; then rm -rf "${OUT:?}/$day"; removed=$((removed + 1)); echo "removed $day"; fi
done < <(find "$OUT" -mindepth 4 -maxdepth 4 -name SHA256SUMS | sort)
find "$OUT" -mindepth 1 -type d -empty -not -path '*/.git/*' -delete 2>/dev/null || true

find "$OUT" -mindepth 4 -maxdepth 4 -name SHA256SUMS | sed "s|^$OUT/||; s|/SHA256SUMS$||" | sort > "$OUT/days.txt"
cat > "$OUT/README.md" <<'EOF'
# Arch package lists for DiscoveryOS

Copies of Arch Linux's package lists (`core.db`, `extra.db`, `multilib.db`)
from https://archive.archlinux.org/repos/, one folder per day, unchanged.
DiscoveryOS computers fetch them from here because it is quick everywhere,
and from the archive when a day is not here. A daily job fills this branch
(`tools/package-lists.sh` on `main`) and removes days older than twelve days.
The branch is rewritten each time, so it has no history worth keeping.
EOF
echo "days kept: $(wc -l < "$OUT/days.txt"), added $added, removed $removed, not available $missing"
# Nothing at all to offer is a failure worth a look; a single late day is not.
[ -s "$OUT/days.txt" ]
