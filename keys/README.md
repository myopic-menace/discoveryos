# keys

`discovery-os.pub` is the public half of the DiscoveryOS signing key. It is
safe to publish: it only lets people check that a release came from the
owner. Every release's `SHA256SUMS` is signed with the private half, and
computers running DiscoveryOS install a release only when the signature
matches this file.

The private key (`discovery-os.key`) is kept by the owner in
`~/.config/discovery-os/`, with a backup somewhere safe, and (since 5.41, by
the owner's choice) as the encrypted Actions secret `DISCOVERY_SIGNING_KEY`,
so the release build signs and publishes by itself. It is never added to this
repository. `.gitignore` refuses `*.key` files as a second guard.

Check a download:

    minisign -Vm SHA256SUMS -p discovery-os.pub
    sha256sum -c --ignore-missing SHA256SUMS
