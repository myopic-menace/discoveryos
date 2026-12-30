---
title: Health Connect (steps, weight, sleep, heart from the watch)
when: health*, sleep*, heart*, health connect, watch, steps, weight, heart rate, exercise, workout, calories, body, fitness
---
In AndroidManifest.xml a `<uses-permission>` for each kind: `android.permission.health.READ_STEPS`, `READ_WEIGHT`, `WRITE_WEIGHT`, `READ_SLEEP`, `READ_HEART_RATE`. Without this part inside `<application>` the phone never asks the person:

```xml
<activity-alias android:name=".HealthPrivacy" android:exported="true" android:targetActivity=".MainActivity" android:permission="android.permission.START_VIEW_PERMISSION_USAGE">
    <intent-filter>
        <action android:name="android.intent.action.VIEW_PERMISSION_USAGE" />
        <category android:name="android.intent.category.HEALTH_PERMISSIONS" />
    </intent-filter>
</activity-alias>
```

{{src/forge/app/Health.java}}

{{src/forge/app/MainActivity.java}}
