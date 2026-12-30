---
title: Daily reminders and notifications
when: remind, reminder, notification, notify, alarm, every day, daily, evening, morning, time of day, schedule, bell, permission
---
In AndroidManifest.xml above `<application>`: `<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />` and the same with `RECEIVE_BOOT_COMPLETED`. Inside it:

```xml
<receiver android:name=".Reminder" android:exported="false">
    <intent-filter>
        <action android:name="android.intent.action.BOOT_COMPLETED" />
        <action android:name="android.intent.action.MY_PACKAGE_REPLACED" />
        <action android:name="android.intent.action.TIME_SET" />
        <action android:name="android.intent.action.TIMEZONE_CHANGED" />
    </intent-filter>
</receiver>
```

{{src/forge/app/Reminder.java}}

{{src/forge/app/MainActivity.java}}
