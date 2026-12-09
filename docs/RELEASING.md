# Releasing DiscoveryOS

Code and releases live on GitHub (`myopic-menace/discoveryos`). Each release
has the upgrade file, the ISO (when it is under GitHub's 2 GiB limit),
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
2. **Push and tag.**

       git push
       git tag v5.37 && git push origin v5.37

3. **Wait for `Release build`** (Actions tab, about 1 to 2 hours). It tests,
   makes the upgrade file and the ISO, and leaves a **draft** release that
   nobody else can see.
4. **Sign and publish, on the owner's computer:**

       bash tools/sign-release.sh 5.37

   It downloads the draft's `SHA256SUMS` and upgrade file, checks them,
   signs `SHA256SUMS`, makes sure the key matches `keys/discovery-os.pub`,
   then publishes. From that moment every DiscoveryOS computer is offered
   the build. Do it within 30 days, while GitHub keeps the build's files.
   One-time set-up: `sudo pacman -S --needed minisign github-cli`, then
   `gh auth login`.

## If something goes wrong

- **The tag does not match:** `Release build` stops if the tag is not the
  version in `data/release.json`. Delete the tag (`git push origin :v5.37`),
  fix, tag again.
- **A build failed:** fix, then run `Release build` again from the Actions
  tab with the same tag. It replaces the draft and never touches a
  published release.
- **The ISO is over 2 GiB:** it is not attached to the release. Download it
  from the `Release build` run's files (the `iso` artifact, kept 30 days).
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
