# Contributing to DiscoveryOS

Thanks for wanting to help. Bug reports, ideas and pull requests are all
welcome. This page explains how the project is put together and what makes a
change easy to accept.

## What DiscoveryOS is trying to be

Every change is weighed against a few rules:

1. **Reliability and security are invisible.** They are assumed, not shown.
   No dashboards, scores or reports asking for attention. Speak up only when
   the person has to act, in one plain sentence with a button that fixes it.
2. **Complexity is hidden, not removed.** Clever internals are fine; the
   person using the computer should never have to see them. A feature should
   take day-to-day work away, not add options.
3. **People who never open a terminal come first.** Every terminal command
   should have a button somewhere in Ground Control.
4. **No baked-in assumptions.** DiscoveryOS is for anyone. Nothing in the code,
   tests or comments should assume a particular household, person or machine.
5. **No downside, or no ship.** Prefer changes that cost nothing at startup,
   add no bloat and break no existing workflow (updates, sleep, docks,
   Bluetooth, firmware updates, signing).
6. **AI only where it works well**, and never on by default.

## Reporting bugs and asking for features

- Search the [existing issues](https://github.com/myopic-menace/discoveryos/issues) first.
- Use the **Bug report** or **Feature request** form when you
  [open an issue](https://github.com/myopic-menace/discoveryos/issues/new/choose).
- On DiscoveryOS, **Ground Control › Report a bug** (or `discovery bug`)
  gathers the logs for you into `~/Downloads/discovery-reports/`. Attach that
  file, after checking it holds nothing you'd rather keep private.
- Security problems go through [SECURITY.md](SECURITY.md), not public issues.

## Working on the code

Everything DiscoveryOS adds is written in Rust, in three crates:

| Folder | What it is |
| --- | --- |
| `crates/discovery-core/` | Versions, updates, settings carry-over, keyboards, the app catalog |
| `crates/discovery/` | The `discovery` command |
| `crates/discovery-installer/` | The installer window and its disk helper, and Ground Control |
| `iso/` | The archiso profile: packages, services, defaults, the unlock screen |
| `data/` | The app catalog, release notes and the offline guide |
| `tools/`, `tests/` | Build helpers and the test scripts |

More detail: [docs/BUILDING.md](docs/BUILDING.md) and
[docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md).

### The look

Every window and page uses the **Northlight** look, new ones included:
colours, fonts and widget styles come only from `style.rs` (and the few
other places listed in [docs/DESIGN.md](docs/DESIGN.md)), never from a
colour typed into a screen. Teal-slate glass, no boxes where space will do,
one lit teal button per screen, teal for good, rose for problems, and the
thick aurora only on rings, sliders and progress.

### Before you open a pull request

```sh
cargo test --workspace            # unit tests
cargo run -p discovery-installer  # the installer in demonstration mode; it never touches a drive
sudo bash tests/run-all.sh        # every check CI runs (needs shellcheck and btrfs-progs)
```

The `Check` workflow runs `tests/run-all.sh` on every pull request. Shell
scripts must pass `shellcheck`; CI's version is older and stricter than most,
so fix every warning rather than silencing it.

- **Keep pull requests small** and about one thing. Explain *why* in the
  description, and how you tested it (unit tests, a virtual machine, real
  hardware).
- **Write for people.** Messages the user sees are plain sentences without
  jargon, and say what to do next.
- **Update the docs with the change.** If behaviour changes, say so in the
  pull request so the guide and release notes can follow.
- **Don't bump `data/release.json`.** A new version there starts a release
  build, so the maintainer does it when a release is ready.
- **Nothing the ISO build can't see.** The ISO compiles from a copy without
  `iso/`, `tools/`, `tests/` or `docs/`, so crates must not `include_str!`
  files from those folders.

## Licence

By contributing you agree that your work is released under the project's
licence, the [GNU GPL version 3 or later](LICENSE).
