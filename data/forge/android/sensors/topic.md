---
title: Steps, location and other sensors
when: gps*, location*, pedometer*, compass*, steps, walk, where, map, place, distance, sensor, shake, tilt, move, run, route
---
In AndroidManifest.xml: `<uses-permission>` for `android.permission.ACTIVITY_RECOGNITION`, `ACCESS_COARSE_LOCATION`, `ACCESS_FINE_LOCATION`, and `<uses-feature android:name="android.hardware.sensor.stepcounter" android:required="false" />`. The counter only tells this app something while it is open; it catches up on the steps in between. For shaking or tilting: `Sensor.TYPE_ACCELEROMETER`, no permission.

{{src/forge/app/MainActivity.java}}
