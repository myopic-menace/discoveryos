# keys

`discovery-os.pub` is the public half of the DiscoveryOS signing key. It is
safe to publish: it only lets people check that a release came from the
owner. Every release's `SHA256SUMS` is signed with the private half, and
GitHub's release build refuses to copy a release to the mirrors unless the
signature matches this file.

The private key (`discovery-os.key`) stays on the owner's own computer in
`~/.config/discovery-os/`, with a backup somewhere safe. It is never added to
this repository, to GitHub's secrets, or anywhere online. `.gitignore`
refuses `*.key` files as a second guard.

Check a download:

    minisign -Vm SHA256SUMS -p discovery-os.pub
    sha256sum -c --ignore-missing SHA256SUMS
