# Releasing DiscoveryOS

Code and releases live on GitHub (`myopic-menace/discoveryos`). Each release
has the upgrade file, the ISO as one file (under GitHub's 2 GiB limit),
`SHA256SUMS` and its signature `SHA256SUMS.minisig`.

Computers running DiscoveryOS 5.37 or later find a new release by
themselves: Ground Control › Updates offers it, and `discovery upgrade`
installs it. They install a release only when `SHA256SUMS` carries a valid
signature from the key in `keys/discovery-os.pub` for that exact build, and
the upgrade file matches it. Drafts are never offered.

The signing key is the owner's (`~/.config/discovery-os/discovery-os.key`).
It is also stored as the encrypted Actions secret `DISCOVERY_SIGNING_KEY`, so
`Release build` signs and publishes by itself. Without that secret, releases
stay drafts until the owner signs them (step 4).

One-time set-up of the secret, on the owner's computer (gh signed in):

    gh secret set DISCOVERY_SIGNING_KEY -R myopic-menace/discoveryos < ~/.config/discovery-os/discovery-os.key

## Each release

1. **Bump the version.** Add the new entry at the top of `data/release.json`
   and the version line at the top of the guide, `data/guide.html`. The guide
   is edited right there: say how things are now, in place of what was there
   before, and leave what changed to `data/release.json`. `tests/guide.py`
   checks its commands, links and the places it names on the screens.
   When this build takes care of a step that Arch's news asks for by hand
   (`news.rs`), add that note's link to the entry's `"news"` list: computers
   running or upgrading to the build are then not held by it.
2. **Push to main.** A new version in `data/release.json` starts
   `Release build` by itself (it can also be started from the Actions tab).
3. **Wait for `Release build`** (Actions tab, about 30 minutes). It tests,
   makes the upgrade file and the ISO, signs `SHA256SUMS` with the stored
   key, checks the signature against `keys/discovery-os.pub` and publishes
   `v5.37`. From that moment every DiscoveryOS computer is offered it.
4. **Only without the stored key: sign and publish on the owner's computer.**
   The build then leaves a draft that nobody else can see:

       bash tools/sign-release.sh 5.37

   It downloads the draft's `SHA256SUMS` and upgrade file, checks them,
   signs `SHA256SUMS`, makes sure the key matches `keys/discovery-os.pub`,
   then publishes. From that moment every DiscoveryOS computer is offered
   the build. Do it within 30 days, while GitHub keeps the build's files.
   One-time set-up: `sudo pacman -S --needed minisign github-cli`, then
   `gh auth login`.

## The ISO stays one file

GitHub takes release files up to 2 GiB, and the ISO goes up whole (5.92:
about 1.9 GB). Zen and the calculator download on first start instead of
riding on the ISO, the system image is packed with xz, and the USB stick's
startup image leaves out graphics firmware. `build.sh` warns when an ISO
comes within 150 MB of the limit, and `Release build` stops before the draft
when it is over. Then move something big to a first-start download rather
than splitting the ISO. The website's Download button links straight to the
newest release's ISO.

## If something goes wrong

- **A build failed:** fix and push again (or run `Release build` from the
  Actions tab). It replaces the draft and never touches a published
  release; a version that is already published is skipped.
- **The ISO is over 2 GiB:** `Release build` stops at "Sums and release
  notes" and makes no draft. See "The ISO stays one file" above.
- **A published release is bad:** never replace its files. Publish the next
  version with the fix. Computers never go back to an older build by
  themselves.
- **The key is lost:** make a new one, commit the new `keys/discovery-os.pub`
  and release. Computers that still have the old public key refuse that
  release, so they need the upgrade file once (download it into Downloads,
  then `discovery upgrade`); it brings the new public key.

## One-off downloads

Large extras that are not part of the ISO get a release of their own, so the
code repository stays small, for example the Borealis icon set. Their tags
do not start with `v`, so `discovery upgrade` ignores them, but mark them
as not the latest release so GitHub keeps pointing at the newest build.
