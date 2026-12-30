---
title: Playing music or books aloud with the screen off
when: music*, songs*, podcast*, song, play, player, audio, sound, audiobook, radio, headphones, car, lock screen, mp3, playlist
ready: src/forge/app/Player.java
---
`Player.java` is there already, whole: it plays a list, goes on with the screen off, and obeys headphones, calls and the lock screen. Don't write it again; use `player.play(songs, first)`, `go()`, `pause()`, `skip(1)`, `skip(-1)`, `now()` (null when nothing), `plays()`, and `player.changed` to draw anew. A song is `new Player.Song(uri, title, artist)`; the uri may also be a file or an https address (then add INTERNET).

In AndroidManifest.xml: `<uses-permission>` for `android.permission.FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `WAKE_LOCK`, `READ_MEDIA_AUDIO`, and `READ_EXTERNAL_STORAGE` with `android:maxSdkVersion="32"`. Inside `<application>`:

`<service android:name=".Player" android:exported="false" android:foregroundServiceType="mediaPlayback" />`

In an activity with `implements ServiceConnection`:

{{src/forge/app/MainActivity.java}}
