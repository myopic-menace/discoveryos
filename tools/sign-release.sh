#!/usr/bin/env bash
# Signs a release that GitHub built, then publishes it. Run it on your own
# computer, where the signing key is; the key never goes to GitHub.
#
#     bash tools/sign-release.sh 5.37            check the upgrade file, sign, publish
#     bash tools/sign-release.sh 5.37 --full     also download and check the ISO first
#
# Needs: gh (signed in with 'gh auth login') and minisign or rsign.
# Publishing makes every DiscoveryOS computer offer the build.
set -euo pipefail

REPO="${DISCOVERY_REPO:-myopic-menace/discoveryos}"
KEY="${DISCOVERY_KEYS:-${XDG_CONFIG_HOME:-$HOME/.config}/discovery-os}/discovery-os.key"

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
fail() { printf '\n\033[1;31mStopped:\033[0m %s\n' "$*" >&2; exit 1; }

V="${1:-}"; FULL="${2:-}"
[ -n "$V" ] || fail "say which build, e.g. bash tools/sign-release.sh 5.37"
TAG="v${V#v}"; V="${TAG#v}"
[ "$(id -u)" != 0 ] || fail "run this as yourself, without sudo."
command -v gh >/dev/null || fail "gh is needed: sudo pacman -S github-cli, then gh auth login"
gh auth status >/dev/null 2>&1 || fail "gh is not signed in: gh auth login"
[ -f "$KEY" ] || fail "no signing key at $KEY (restore it from your backup)."
if command -v minisign >/dev/null; then SIGNER=minisign
elif command -v rsign >/dev/null; then SIGNER=rsign
else fail "minisign is needed: sudo pacman -S minisign"; fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"

say "1/4  Fetching $TAG from $REPO"
# Plain REST calls only (drafts are listed for the owner, not found by tag).
gh api "repos/$REPO/releases?per_page=1" >/dev/null || fail "GitHub could not be reached (or gh is not signed in)."
pick() { gh api "repos/$REPO/releases?per_page=50" --jq "[.[] | select(.tag_name == \"$TAG\")][0] | $1 // empty"; }
id="$(pick .id)"
[ -n "$id" ] || fail "there is no release $TAG yet. Has the Release build finished?"
[ "$(pick .draft)" = true ] || fail "$TAG is already published."
asset() { # NAME: download one file of the release
    local aid
    aid="$(pick "(.assets[] | select(.name == \"$1\") | .id)")"
    [ -n "$aid" ] || return 1
    gh api -H 'Accept: application/octet-stream' "repos/$REPO/releases/assets/$aid" > "$1"
}
asset SHA256SUMS || fail "the draft has no SHA256SUMS."
up="discovery-upgrade-build$V.tar.gz"
asset "$up" || fail "the draft has no $up."
# A draft has no tag yet (publishing makes it): read the key from the commit it was built from.
commit="$(pick .target_commitish)"
gh api -H 'Accept: application/vnd.github.raw' "repos/$REPO/contents/keys/discovery-os.pub?ref=$commit" > discovery-os.pub \
    || fail "keys/discovery-os.pub is missing from the repository."

say "2/4  Checking the files against SHA256SUMS"
sha256sum -c --ignore-missing SHA256SUMS
if [ "$FULL" = --full ]; then
    iso="discovery-os-$V-x86_64.iso"
    if ! asset "$iso"; then
        # In parts (over 2 GiB), or only in the build's files.
        grep -o "$iso\.part[0-9]*" SHA256SUMS | while read -r part; do asset "$part"; done
        if ls "$iso".part* >/dev/null 2>&1; then
            cat "$iso".part* > "$iso"
        else
            run="$(pick .body | sed -n 's/.*build-run: \([0-9]*\).*/\1/p')"
            aid="$(gh api "repos/$REPO/actions/runs/$run/artifacts" --jq '.artifacts[] | select(.name == "iso") | .id')"
            gh api "repos/$REPO/actions/artifacts/$aid/zip" > iso.zip && unzip -q iso.zip
        fi
    fi
    sha256sum -c --ignore-missing SHA256SUMS
    sha256sum -c --ignore-missing SHA256SUMS 2>/dev/null | grep -q "^$iso: OK" || fail "the ISO does not match SHA256SUMS; nothing was published."
fi

say "3/4  Signing SHA256SUMS with your key"
# Computers check releases with classic Ed25519 keys (the public key starts
# with RW). minisign 2.0 makes post-quantum keys by default, which they
# cannot check yet: -E keeps it on the classic key.
head -n 2 discovery-os.pub | tail -n 1 | grep -q '^RW' \
    || fail "keys/discovery-os.pub is not a classic Ed25519 key (it should start with RW); nothing was published."
if [ "$SIGNER" = minisign ]; then
    E=()
    minisign -h 2>&1 | grep -q -- '-E' && E=(-E)
    minisign -S "${E[@]}" -s "$KEY" -m SHA256SUMS -x SHA256SUMS.minisig -t "DiscoveryOS $V"
else
    rsign sign -s "$KEY" -x SHA256SUMS.minisig -t "DiscoveryOS $V" SHA256SUMS
fi
{ [ -s SHA256SUMS.minisig ] && sed -n 2p SHA256SUMS.minisig | grep -q '^R[UW]'; } \
    || fail "the signature is not a classic Ed25519 one, so computers could not check it; nothing was published."
# The key must match the public key everyone checks with.
if command -v minisign >/dev/null; then
    minisign -Vm SHA256SUMS -p discovery-os.pub >/dev/null || fail "your key does not match keys/discovery-os.pub; nothing was published."
else
    rsign verify -p discovery-os.pub -x SHA256SUMS.minisig SHA256SUMS >/dev/null || fail "your key does not match keys/discovery-os.pub; nothing was published."
fi

say "4/4  Publishing"
old="$(pick '(.assets[] | select(.name == "SHA256SUMS.minisig") | .id)')"
[ -z "$old" ] || gh api -X DELETE "repos/$REPO/releases/assets/$old" >/dev/null
gh api -X POST -H 'Content-Type: application/octet-stream' --input SHA256SUMS.minisig \
    "https://uploads.github.com/repos/$REPO/releases/$id/assets?name=SHA256SUMS.minisig" >/dev/null
gh api -X PATCH "repos/$REPO/releases/$id" -F draft=false -f make_latest=true >/dev/null
echo "Published: https://github.com/$REPO/releases/tag/$TAG"
echo "Every DiscoveryOS computer is offered it now (Ground Control › Updates, or discovery upgrade)."
