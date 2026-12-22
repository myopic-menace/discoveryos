# The Android app around a page

Local AI turns a self-contained page into an Android app (`localai_apk.rs`). The app is this small shell, built once and kept in
`crates/discovery-core/assets/android-shell.apk`; making an app puts the page, its name and its icon into it and signs it with a key made
on the person's own computer. So making an app needs no Android tools and no internet.

`bash tools/android-shell/build.sh` builds the shell again (needs `ANDROID_HOME` with a build-tools and a platform, and a JDK). The
"Android shell" workflow does the same and tries made apps in an emulator.

Three words in the manifest are swapped for each app: `app.discovery.placeholder` (its id), `ShellAppName` and `9.9.9`. The internet
permission is there only for pages that ask for it.
