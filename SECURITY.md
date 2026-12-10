# Security policy

## Supported versions

Only the newest release gets fixes. Installed computers move to it by
themselves (Ground Control › Updates, or `discovery upgrade`), so please check
that a problem still happens on the latest release before reporting it.

## Reporting a vulnerability

Please **don't open a public issue** for a security problem. Report it
privately on GitHub instead: open the repository's
[Security tab](https://github.com/myopic-menace/discoveryos/security) and
choose **Report a vulnerability**.

Include what is affected, how to reproduce it and what an attacker could do
with it. You'll get a reply as soon as possible, and credit in the release
notes if you'd like it.

## How releases are protected

Releases are signed. Installed computers only install a release whose
`SHA256SUMS` carries a valid signature from the key in
[`keys/discovery-os.pub`](keys/discovery-os.pub), and whose upgrade file
matches it. See [docs/RELEASING.md](docs/RELEASING.md).
