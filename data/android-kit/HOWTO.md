# An Android app with this kit

Java 17, Android's own classes only (`android.*`, `java.*`). No Kotlin, Compose, AndroidX, Gradle or other library. Runs on Android 12 (API 31) and newer, made for Android 16 (API 36).

## The folder

    app.properties            id, name, version, code (one higher for every new version)
    AndroidManifest.xml       package="forge.app" stays as it is
    res/                      drawable, layout, values, xml ...
    assets/                   files the app reads itself (fonts, web pages)
    src/forge/app/*.java      the code, always `package forge.app;`
    test/*Test.java           plain Java with `static void main`, checked with `assert`

- Every activity, service, receiver and permission has to be in AndroidManifest.xml, with class names as `.MainActivity`.
- The app's real ID is `id` in app.properties. Never write it in code: `getPackageName()`. In the manifest: `android:authorities="${applicationId}.files"`.
- Screens are made in Java with `Ui` (page, text, button, add) as in the starter, or as res/layout files.
- What the person saves goes in `Store` (SQLite). A new table or column: raise the version number and add it in `onUpgrade`, or what they saved is lost.
- Slow work (files, internet, big lists) never on the screen's thread: an `ExecutorService`, then `runOnUiThread`.
- Permissions a person has to allow (`POST_NOTIFICATIONS`, `CAMERA`, location) are asked with `requestPermissions` when they are first needed, and the app goes on without them. `look` and `try` say yes to those AndroidManifest.xml lists.
- A `PendingIntent` needs `FLAG_IMMUTABLE`, a notification a channel and a small icon, `registerReceiver` a flag `RECEIVER_NOT_EXPORTED`.
- An app reaches under the status bar: `Ui.page` keeps clear of it. Pressable things are 48dp or taller.
- Colors come from the theme (`Ui.color`), so the app is right in the dark too.

## The commands

    android check DIR OUT     compiles only, in a second or two
    android build DIR OUT     makes OUT/app.apk
    android test DIR OUT      runs test/
    android look DIR PIC.png --out OUT [--dark] [--large] -- "press New note" "fill Title = Milk" "press Save"
    android try DIR STEPS.txt PICS --out OUT      many tests of the app in one go
    android docs AlarmManager setExact

Errors say `src/forge/app/File.java:12: what is wrong`. `look` opens the app, does the steps, draws the screen and says the words on it; lines that start with `!` are things to put right.

STEPS.txt for `try` is a list of tests. Each starts with nothing saved, and says PASS or FAIL with the reason:

    test: a note is still there later
    press New note
    fill Title = Milk
    press Save
    open again
    see Milk
    gone Nothing here yet

`open again` closes the app and opens it with what it kept. `wait 5 minutes` (seconds, hours, days) lets time pass at once, for timers and for what changes with the day. `home screen` leaves the app: from then on it's the app's widget that is seen and pressed, until `key Back`. `docs` says how Android's classes are really written: use it instead of guessing.
