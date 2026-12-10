<p align="center">
  <img src="docs/images/banner.jpg" alt="DiscoveryOS: a computer that gets out of your way" width="100%">
</p>

<p align="center">
  <a href="https://github.com/myopic-menace/discoveryos/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/myopic-menace/discoveryos?label=release&color=7fd8e6"></a>
  <a href="https://github.com/myopic-menace/discoveryos/actions/workflows/check.yml"><img alt="Tests" src="https://img.shields.io/github/actions/workflow/status/myopic-menace/discoveryos/check.yml?branch=main&label=tests"></a>
  <a href="LICENSE"><img alt="Licence: GPL-3.0-or-later" src="https://img.shields.io/badge/licence-GPL--3.0--or--later-a9b4f0"></a>
</p>

<p align="center">
  <a href="https://myopic-menace.github.io/discoveryos/"><b>Website</b></a> ·
  <a href="https://myopic-menace.github.io/discoveryos/#get"><b>Download</b></a> ·
  <a href="#install">Install</a> ·
  <a href="docs/HOW-IT-WORKS.md">How it works</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

# DiscoveryOS

DiscoveryOS is a Linux desktop built on **Arch Linux** and the **COSMIC**
desktop. It sets itself up in about five minutes, keeps itself up to date and
looks after itself from then on, so it suits someone who has never opened a
terminal as well as someone who has run Arch for years.

- **Simple to set up.** An eight-step installer in plain words. Tell it what
  you'll use the computer for (games, Android apps, AI, creative work and
  more) and the right apps, drivers and firmware arrive with it.
- **Simple every day.** One app, Ground Control, looks after updates,
  backups, apps and fixes. Most days it has nothing to say.
- **Very hard to break.** Updates are built in a copy of the system and
  switched on at the next restart. A version that will not start is dropped
  for the one before it, by itself. Almost everything can be undone.
- **Secure without setting up.** Encrypted drive, firewall on, system files
  locked while you work, and app permissions that ask in plain words.
- **Still real Arch.** Same packages, same `pacman`, same wiki. Everything
  DiscoveryOS adds is written in Rust and lives under one command,
  `discovery`.

## Install

You need a UEFI computer (most from after 2015), 4 GB of memory (8 GB or
more recommended), 25 GB of free drive space and a USB stick of 8 GB or more.

1. **Download** the ISO, one file of about 3 GB, from the
   [website](https://myopic-menace.github.io/discoveryos/#get).
2. **Write it to a USB stick** with
   [Fedora Media Writer](https://flathub.org/apps/org.fedoraproject.MediaWriter),
   [Impression](https://flathub.org/apps/io.gitlab.adhami3310.Impression) or
   [balenaEtcher](https://etcher.balena.io/).
3. **Start the computer from the stick.** Turn Secure Boot off in the
   firmware settings first (you can switch it back on with your own keys after
   installing). The desktop opens with the installer on top, so you can try
   everything before anything is written to your drive.

### Check your download (optional)

Each release has `SHA256SUMS` and its signature `SHA256SUMS.minisig`, made
with the key in [`keys/discovery-os.pub`](keys/discovery-os.pub):

```sh
minisign -Vm SHA256SUMS -p discovery-os.pub
sha256sum -c --ignore-missing SHA256SUMS
```

## Updating

Installed computers update themselves. The system prepares its update in the
background each week and apps update daily; restart when it suits you.

New DiscoveryOS builds show up in **Ground Control › Updates**, or run
`discovery upgrade`. Only releases signed with the key above are installed.
Without internet, put the release's `discovery-upgrade-buildX.Y.tar.gz` in
Downloads and run the same command. No reinstalling, ever.

## Everyday commands

You never need these, but they are there.

| Command | What it does |
| --- | --- |
| `update` | Prepare a system update; restart to use it |
| `discovery` | List the system versions on this computer |
| `discovery back` | Go back a version at the next restart |
| `discovery undo` | Undo the last package change |
| `discovery history FILE` / `restore FILE` | Find and bring back an earlier copy of a file |
| `discovery doctor` | Check that everything is in order (`discovery fix` lists known fixes) |
| `discovery ask QUESTION` | Ask Claude about this computer, if you added it |
| `aur install NAME` | Build an AUR package in a box of its own |

`sudo pacman -S name` installs a package straight away. Packages come from
one dated day of the Arch Linux Archive, so what you add always matches what
is installed.

## Documentation

- **Owner's guide:** on every installed computer in Ground Control › Guide
  and what's new (source: [`data/guide.html`](data/guide.html)).
- **What changed:** each [release](https://github.com/myopic-menace/discoveryos/releases)
  lists its changes; the full history is in [`data/release.json`](data/release.json).
- [How it works](docs/HOW-IT-WORKS.md): versions, updates, the safety net and the drive lock.
- [Building and testing](docs/BUILDING.md): build the ISO yourself with `bash build.sh`.
- [Releasing](docs/RELEASING.md): how releases are built, signed and published.

## Getting help and reporting bugs

- **On DiscoveryOS:** Ground Control › Get help, or Report a bug, which
  gathers the details for you.
- **Here:** [open an issue](https://github.com/myopic-menace/discoveryos/issues/new/choose).
  Please search first, and attach the report from `~/Downloads/discovery-reports/`
  if you have one.
- **Security problems:** please report them privately, as described in
  [SECURITY.md](SECURITY.md).

## Contributing

Ideas, bug reports and pull requests are welcome. Read
[CONTRIBUTING.md](CONTRIBUTING.md) for how the code is laid out, how to run
the tests and what makes a change likely to be accepted.

## Licence

DiscoveryOS's own code is free software under the
[GNU General Public License, version 3 or later](LICENSE). Fonts and vendored
code keep their own licences, listed in [NOTICE](NOTICE). Arch Linux and
COSMIC belong to their projects; Linux is a trademark of Linus Torvalds.
DiscoveryOS is an independent project and is not affiliated with Arch Linux
or System76.
