# Forge's guides

Forge, the part of Local AI that builds apps, works with a model on this
computer, and such a model has little room to read. The guides give it short,
tested examples, one for each need, and it only ever sees the one or two that
fit what is asked. Each guide is optional, a card in Settings with Get and
Remove (or `discovery ai kit guide-web get`), and less than half a megabyte.

| Guide | In `data/forge` | Tried out by |
| --- | --- | --- |
| Web apps | `web/topics/*.md`, ready pieces in `web/ready`, the look in `web/look.css` | `tools/try-web-guide.py` in Chrome |
| COSMIC apps | `cosmic/NAME/`: a whole small app over the Rust kit's starter | `tools/try-cosmic-guide.py` |
| Android apps | `android/NAME/`: a whole small app over the Android kit's starter and `android/look` | `tools/try-android-guide.py` with the Android kit |

The workflow `Forge guides` runs all three on every change.

## A topic

At its top stand `title:`, `when:` (the words of an ask it is picked by; one
with a `*` is enough alone, others need company) and maybe `ready:` (files
that are copied into the app). The text has at most 6,000 characters. In COSMIC
and Android topics `{{file}}` puts in the parts of that file between
`// <part>` and `// </part>`, so what the model reads is what was tried out.
`steps` has the visits: what is pressed and filled in, and what must be seen.

- `basics.md` goes with every question of that kind, so keep it very short.
- `errors.md` has a few lines for each thing a compiler or a test says.
  Several are split by `|`, and ` ... ` stands for anything between.
- `localai_guides.rs` picks topics; its tests have asks in a person's words
  and the topic each must find. Add one for a new topic.

## A new version

1. Change `data/forge` and raise `VERSION`.
2. `python3 tools/pack-forge-guides.py out` says the sizes and checksums: put
   them and the version in `localai_guides.rs`.
3. Merged to main, the workflow puts the files in the release `forge-guides-N`.
