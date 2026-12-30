# The offline Android kit

Forge, the part of Local AI that builds apps, can make native Android apps
without internet once its Android kit is on the computer (its card in Forge's
settings, or `discovery ai kit android get`). Nothing of it is fetched until the person
presses Get, which shows the size and Google's terms first. Remove takes all
of it away. It is about 756 MB to download and takes about 1 GB. A download
that breaks off carries on.

It makes apps in Java 17 with Android's own classes, for Android 12 (API 31)
and newer, up to Android 16 (API 36). Not in it: Kotlin, Compose, AndroidX,
Gradle, Android Studio, the emulator and other people's libraries. A project
with a `build.sh` that uses `dx.jar` is made the old way, with the same tool.

## What is in it and where it comes from

| Part | From | License | In the kit |
| --- | --- | --- | --- |
| Java 21, Eclipse Temurin | github.com/adoptium | GPL 2 with the Classpath exception | `jdk/` |
| Node.js, for an app's JavaScript tests | nodejs.org | MIT | `node/` |
| Android 16's classes and what their documentation is read from | dl.google.com | Android SDK License Agreement | `platform/` |
| aapt2, r8, apksig, androidx.test monitor | dl.google.com | Apache 2.0, r8 BSD | `aapt2/`, `r8.jar`, `apksig.jar`, `look/` |
| dx | the LineageOS prebuilts on GitHub | Apache 2.0 | `dx.jar` |
| Robolectric with Android's own code, JUnit, org.json | repo1.maven.org, or Google's official copy of it when that is too busy | MIT, Apache 2.0, EPL 1.0, public domain and others, in each file | `look/`, `android-all/`, `json.jar` |
| The build program, starter app and guide | this repository, `data/android-kit` | as DiscoveryOS | `bin/`, `tool/`, `starter/`, `HOWTO.md` |

Google's SDK may not be passed on, so DiscoveryOS never does: every file comes
straight from its maker to the person's computer, and Google's terms
(`data/android-kit/GOOGLE-TERMS.txt`, word for word) have to be agreed to
before anything is fetched. Each file is named with its version, size and
checksum in `crates/discovery-core/src/localai_kit_android.rs`; one that
arrives different is thrown away.

As the last step the kit's own programs are compiled and the starter app is
built, opened and used, sealed off from the internet. That shows the kit works.

## What it does

`HOWTO.md` in the kit is the guide the model reads. In short: `android check`,
`build`, `test`, `look` (opens an app without a phone, uses it and takes its
picture), `try` (a list of such tests in one go) and `docs`. Nothing is ever
written into the project; building runs nothing of it.

A web page inside an app isn't drawn by `look` and `try`.
When an app asks for a permission they answer yes, if its manifest lists it.

## Signing, and updating an app that is on a phone

A build isn't signed. `bin/sign` is a separate program that Forge runs outside
the sealed box: it takes a key file, reads the password from standard input,
and runs nothing of the project. No key or password is ever in the kit, a
project, a log or a chat.

Android installs an update over an app only when it is signed with the same
key and its version code is not lower. So:

- With the app's own key, a local build updates the installed app and what it
  saved stays.
- Without it, the update can't be installed over the app. `android build DIR
  OUT --try` makes a copy with its own ID and "(try)" behind its name instead.
  It installs beside the app and can't see or change what that one saved.

Never take the app off the phone to get around this: what it saved goes too.

## Newer versions

Change the address, checksum and size in `localai_kit_android.rs`
(`tests/pinned-online.py` asks the makers whether they are right), then run
the scenario `android-kit` in `tests/vm`: it downloads the kit on a virtual
computer, cuts the internet, and builds, changes, opens, signs and tests apps
there, one of them big. When Google's terms change, replace
`GOOGLE-TERMS.txt` with the text Google shows.
