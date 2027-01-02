#!/usr/bin/env bash
# Installs Ubuntu packages on GitHub's machines (.github/workflows):
#     bash tools/ci/apt.sh PACKAGE…
# A server that stalls or breaks off is asked again, instead of failing or
# holding up the whole run.
set -euo pipefail
ask=(sudo DEBIAN_FRONTEND=noninteractive timeout 240 apt-get -q -o Acquire::Retries=5 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 -o DPkg::Lock::Timeout=120)
log="$(mktemp)"
for try in 1 2 3 4; do
    if "${ask[@]}" update > "$log" 2>&1 && "${ask[@]}" install -y --no-install-recommends "$@" >> "$log" 2>&1; then exit 0; fi
    [ "$try" != 4 ] || break
    echo "The packages did not arrive (try $try of 4); again in $((try * 10)) s. The last line: $(tail -n1 "$log")"
    sleep $((try * 10))
done
tail -n 30 "$log"
exit 1
