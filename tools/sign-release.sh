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
draft="$(gh release view "$TAG" -R "$REPO" --json isDraft -q .isDraft)" \
    || fail "there is no release $TAG yet. Has the Release build finished?"
[ "$draft" = true ] || fail "$TAG is already published."
gh release download "$TAG" -R "$REPO" -p SHA256SUMS -p 'discovery-upgrade-build*.tar.gz'
# A draft has no tag yet (publishing makes it): read the key from the commit it was built from.
commit="$(gh release view "$TAG" -R "$REPO" --json targetCommitish -q .targetCommitish)"
gh api -H 'Accept: application/vnd.github.raw' "repos/$REPO/contents/keys/discovery-os.pub?ref=$commit" > discovery-os.pub \
    || fail "keys/discovery-os.pub is missing from the repository."

say "2/4  Checking the files against SHA256SUMS"
sha256sum -c --ignore-missing SHA256SUMS
if [ "$FULL" = --full ]; then
    if ! gh release download "$TAG" -R "$REPO" -p 'discovery-os-*.iso' 2>/dev/null; then
        run="$(gh release view "$TAG" -R "$REPO" --json body -q .body | sed -n 's/.*build-run: \([0-9]*\).*/\1/p')"
        gh run download "$run" -R "$REPO" -n iso
    fi
    sha256sum -c SHA256SUMS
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
[ -s SHA256SUMS.minisig ] && sed -n 2p SHA256SUMS.minisig | grep -q '^R[UW]' \
    || fail "the signature is not a classic Ed25519 one, so computers could not check it; nothing was published."
# The key must match the public key everyone checks with.
if command -v minisign >/dev/null; then
    minisign -Vm SHA256SUMS -p discovery-os.pub >/dev/null || fail "your key does not match keys/discovery-os.pub; nothing was published."
else
    rsign verify -p discovery-os.pub -x SHA256SUMS.minisig SHA256SUMS >/dev/null || fail "your key does not match keys/discovery-os.pub; nothing was published."
fi

say "4/4  Publishing"
gh release upload "$TAG" -R "$REPO" SHA256SUMS.minisig --clobber
gh release edit "$TAG" -R "$REPO" --draft=false --latest
echo "Published: https://github.com/$REPO/releases/tag/$TAG"
echo "Every DiscoveryOS computer is offered it now (Ground Control › Updates, or discovery upgrade)."
