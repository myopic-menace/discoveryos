# The Android app around a page

Local AI turns a self-contained page into an Android app (`localai_apk.rs`). The app is this small shell, built once and kept in
`crates/discovery-core/assets/android-shell.apk`; making an app puts the page, its name and its icon into it and signs it with a key made
on the person's own computer. So making an app needs no Android tools and no internet.

`bash tools/android-shell/build.sh` builds the shell again (needs `ANDROID_HOME` with a build-tools and a platform, and a JDK). The
"Android shell" workflow does the same, and "Try an Android app" tries a made app (`try.html`, driven by `try.py`) on emulated phones.

- `phone.js` (with `pretend.js` in `crates/discovery-core/assets/android`) is `window.Phone`, what a page can ask of the phone.
  It is put into each page when the app is made, so changing it alone doesn't need a new shell. It talks to `Calls.java`.
- `pretend.js` is a made-up phone behind the same `phone.js`, for trying a page in a browser.
- `localai_apk.rs` tells the model how to use it (`HOW`, `PARTS`) and lists its names (`NAMES`).

The manifest declares everything any app may need. `part_of` in `localai_apk.rs` says what each piece is for, and what a page doesn't use
is taken out when its app is made. Something new in the manifest goes there too; a test checks it.

Words in the manifest that are swapped for each app: `app.discovery.placeholder` (its id, also in `.files`), `ShellAppName` and `9.9.9`.
Files, songs, icons and book pages reach the page at `https://app.local/` (`Serve.java`); what comes from outside the app is served so
that nothing in it can run.
