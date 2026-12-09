# Releasing DiscoveryOS

Code and releases live on GitHub (`myopic-menace/discoveryos`). Each release
has the upgrade file, the ISO (in parts when it is over GitHub's 2 GiB limit),
`SHA256SUMS` and its signature `SHA256SUMS.minisig`.

Computers running DiscoveryOS 5.37 or later find a new release by
themselves: Ground Control › Updates offers it, and `discovery upgrade`
installs it. They install a release only when `SHA256SUMS` carries a valid
signature from the key in `keys/discovery-os.pub` for that exact build, and
the upgrade file matches it. Drafts are never offered.

The signing key stays on the owner's computer
(`~/.config/discovery-os/discovery-os.key`). GitHub only ever sees the
public half.

## Each release

1. **Bump the version.** Add the new entry at the top of `data/release.json`
   and update the guide, `data/guide.html` (`bash tools/make-guide-html.sh
   GUIDE.md RULES.json`, made from the private guide with the private rules
   file) and the roadmap, as for every build.
2. **Push to main.** A new version in `data/release.json` starts
   `Release build` by itself (it can also be started from the Actions tab).
3. **Wait for `Release build`** (Actions tab, about 1 to 2 hours). It tests,
   makes the upgrade file and the ISO, and leaves a **draft** release
   `v5.37` that nobody else can see. Publishing it makes the tag.
4. **Sign and publish, on the owner's computer:**

       bash tools/sign-release.sh 5.37

   It downloads the draft's `SHA256SUMS` and upgrade file, checks them,
   signs `SHA256SUMS`, makes sure the key matches `keys/discovery-os.pub`,
   then publishes. From that moment every DiscoveryOS computer is offered
   the build. Do it within 30 days, while GitHub keeps the build's files.
   One-time set-up: `sudo pacman -S --needed minisign github-cli`, then
   `gh auth login`.

## If something goes wrong

- **A build failed:** fix and push again (or run `Release build` from the
  Actions tab). It replaces the draft and never touches a published
  release; a version that is already published is skipped.
- **The ISO is over 2 GiB:** it goes up as `….iso.part0`, `….iso.part1`;
  `cat discovery-os-X.Y-x86_64.iso.part* > discovery-os-X.Y-x86_64.iso`
  joins them, and `SHA256SUMS` lists the whole ISO and each part. The
  whole ISO is also in the `Release build` run's files (`iso`, kept 30 days).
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
