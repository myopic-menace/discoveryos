#!/usr/bin/env bash
# Signs the list inside an upgrade file (5.84), so the file can be checked
# on its own, offline, before anything in it runs:
#
#     bash tools/sign-upgrade.sh KEYFILE out/discovery-upgrade-buildX.Y.tar.gz
#
# The key is a classic Ed25519 minisign key without a password (as the
# release build has it). Adds SHA256SUMS.minisig, with the trusted comment
# "DiscoveryOS X.Y upgrade", next to the file's own SHA256SUMS and packs the
# file again in place. Uses minisign, or tools/minisign-sign.py without it.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
KEY="${1:?the signing key}"
FILE="$(realpath "${2:?the upgrade file}")"
NAME="$(basename "$FILE" .tar.gz)"
V="${NAME#discovery-upgrade-build}"
case "$V" in ""|*[!0-9.]*) echo "not an upgrade file name: $NAME.tar.gz"; exit 1 ;; esac

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
tar -xzf "$FILE" -C "$work"
[ -f "$work/$NAME/SHA256SUMS" ] || { echo "$NAME.tar.gz has no $NAME/SHA256SUMS"; exit 1; }
comment="DiscoveryOS $V upgrade"
if command -v minisign >/dev/null && minisign -S -s "$KEY" -m "$work/$NAME/SHA256SUMS" -x "$work/$NAME/SHA256SUMS.minisig" -t "$comment" </dev/null; then
    :
else
    python3 -I "$HERE/tools/minisign-sign.py" "$KEY" "$work/$NAME/SHA256SUMS" "$comment"
fi
sed -n 2p "$work/$NAME/SHA256SUMS.minisig" | grep -q '^R[UW]' || { echo "the signature is not a classic Ed25519 one"; exit 1; }
# Computers check it with keys/discovery-os.pub (the release key): a test key is checked against DISCOVERY_PUB.
PUB="${DISCOVERY_PUB:-$HERE/keys/discovery-os.pub}"
if command -v minisign >/dev/null && [ -f "$PUB" ]; then
    minisign -Vq -m "$work/$NAME/SHA256SUMS" -x "$work/$NAME/SHA256SUMS.minisig" -p "$PUB" || { echo "the key does not match $PUB"; exit 1; }
fi
tar --owner=0 --group=0 --numeric-owner -czf "$FILE.new" -C "$work" "$NAME"
mv "$FILE.new" "$FILE"
echo "Signed the list inside $NAME.tar.gz ($comment)"
