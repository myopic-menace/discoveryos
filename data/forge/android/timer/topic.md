---
title: Countdown that rings on time with the app closed
when: timer*, countdown*, stopwatch*, alarm clock, ring, minutes, seconds, pause, pomodoro, egg, workout, rest, wake up
---
In AndroidManifest.xml: `<uses-permission>` for `android.permission.POST_NOTIFICATIONS`, `VIBRATE`, `USE_EXACT_ALARM`, and `SCHEDULE_EXACT_ALARM` with `android:maxSdkVersion="32"`; inside `<application>`: `<receiver android:name=".Ring" android:exported="false" />`.

{{src/forge/app/Ring.java}}

{{src/forge/app/MainActivity.java}}
