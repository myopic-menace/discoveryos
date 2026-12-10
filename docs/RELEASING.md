# Releasing DiscoveryOS

Code and releases live on GitHub (`myopic-menace/discoveryos`). Each release
has the upgrade file, the ISO (in parts when it is over GitHub's 2 GiB limit),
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
   and update the guide, `data/guide.html` (`bash tools/make-guide-html.sh
   GUIDE.md RULES.json`, made from the private guide with the private rules
   file) and the roadmap, as for every build.
2. **Push to main.** A new version in `data/release.json` starts
   `Release build` by itself (it can also be started from the Actions tab).
3. **Wait for `Release build`** (Actions tab, about 45 minutes). It tests,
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

## The one-file ISO on SourceForge

GitHub takes files up to 2 GiB, so the 3 GB ISO is in parts on each release.
The website's Download button gives people one whole ISO from SourceForge
instead (`https://sourceforge.net/projects/discoveryos/files/latest/download`).

After every `Release build`, the `Mirror the ISO` workflow downloads the
newest published release, checks its signature and sums exactly as an
installed computer would, joins the parts, uploads the ISO with `SHA256SUMS`
and `SHA256SUMS.minisig` to a folder per version on SourceForge, and makes it
the default download. A failed upload only leaves a warning: the website then
still offers the build before. Run `Mirror the ISO` from the Actions tab to
retry, or to mirror one version by number.

One-time set-up, by the owner:

1. Make a SourceForge account, then a project named **DiscoveryOS** whose
   web address is `sourceforge.net/projects/discoveryos`.
2. On your computer (gh signed in), store your SourceForge user name and a
   new upload key on GitHub, and print the key's public half:

        read -rp "SourceForge user name: " u && ssh-keygen -q -t ed25519 -N "" -C discoveryos-mirror -f ~/.config/discovery-os/sourceforge && gh secret set SOURCEFORGE_USER -R myopic-menace/discoveryos --body "$u" && gh secret set SOURCEFORGE_SSH_KEY -R myopic-menace/discoveryos < ~/.config/discovery-os/sourceforge && cat ~/.config/discovery-os/sourceforge.pub

3. Paste that public key into SourceForge › Account Settings › SSH Settings.
4. In SourceForge › Account Settings, generate a **Releases API key**, then
   store it and mirror the current release:

        gh secret set SOURCEFORGE_API_KEY -R myopic-menace/discoveryos && gh workflow run mirror.yml -R myopic-menace/discoveryos

## If something goes wrong

- **A build failed:** fix and push again (or run `Release build` from the
  Actions tab). It replaces the draft and never touches a published
  release; a version that is already published is skipped.
- **The ISO is over 2 GiB:** it goes up as `….iso.part0`, `….iso.part1`;
  `cat discovery-os-X.Y-x86_64.iso.part* > discovery-os-X.Y-x86_64.iso`
  joins them, and `SHA256SUMS` lists the whole ISO and each part. The
  whole ISO is also in the `Release build` run's files (`iso`, kept 30 days),
  and on SourceForge once `Mirror the ISO` has run.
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
