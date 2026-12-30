# Forge, the app builder

Forge is the part of Local AI that makes whole apps with a model on this
computer. The person says in a chat what they'd like. Forge asks up to four
questions, shows a short plan, and after a yes builds the app a piece at a
time. Each piece is written, put together, opened and tested; what goes wrong
goes back to the model until it's right, or the piece is left out and said so.
It can be stopped at any time and carries on where it was.

## What it makes

| Kind | Made of | Needs |
| --- | --- | --- |
| A desktop app | pages, sealed off from the internet, in the app menu | nothing |
| An Android app | the same pages in a ready-made shell, signed here | nothing |
| A COSMIC app | Rust, opened with `local-ai --run-app ID` | the Rust kit (`RUST-KIT.md`) |
| An Android app with widgets, services and the like | Java | the Android kit (`ANDROID-KIT.md`) |
| A change to an app of the person's own | whatever it is made of | the Android kit and its saved code |

The kits and the three guides (`FORGE-GUIDES.md`) are cards in Settings ›
Forge. Nothing of them is fetched before Get is pressed.

## Where it is in the code

- `localai_build.rs`: plan, pieces, trying out, undo points, the chat's side.
- `localai_build_native.rs`: the compiled kinds, through the kits.
- `localai_build_own.rs`: changing apps that were there before.
- `localai_build_guide.rs`: which example and ready files go with a piece.
- `localai_box.rs`: the sealed box everything it made is built and run in.
- `localai_code.rs`: the code saved from GitHub, and the keys.
- `local-ai/src/app/forge.rs`: the page in Settings; `run_app.rs`: opening a
  COSMIC app.

## Rules it keeps

- What a model wrote never runs outside the box: no internet, no files but its
  own folder, no other apps. The box gets a scratch copy, never the code itself.
- A finished COSMIC app stays in a box too. Its window comes through a socket
  the desktop knows as a boxed app's.
- The person's own code is only changed after the changed app was built and its
  tests pass as before. Undo puts back every file.
- Nothing is ever sent to GitHub, and saving again never writes over what was
  changed here: a newer copy goes beside it.
- Signing keys are given by the person, checked against the app's own
  certificate, and kept where neither a model nor made code can read them.
- An update of an app of theirs keeps its version number. A phone refuses only
  lower ones, so the next version from GitHub still installs over it.

## Trying it with a real model

The ignored tests in `localai_build_tests.rs` say how at their top:
`a_real_model_builds_it`, `a_real_kit_tries_its_starter`,
`a_real_app_is_changed` and `an_app_goes_by_the_guide`.

## What a model of 35B manages (December 2026)

Seen with Qwen4 35B-A3B in a 2-bit file; the usual 4-bit one is at least as good.

- A new app of about 5 to 10 pieces, some 300 to 1,000 lines: from one paragraph, with a correction or two for every other piece.
- A change to an app far bigger than that (Lumen, 13,673 lines in one file), when it touches a few functions.
- Not in one go: an app of Lumen's own size. That is many asks, one part at a time.
