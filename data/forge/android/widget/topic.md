---
title: A widget for the home screen
when: widget*, home screen, launcher, at a glance, without opening
---
A widget can only hold LinearLayout, FrameLayout, RelativeLayout, GridLayout, TextView, ImageView, Button, ProgressBar, Chronometer and ListView, and shows only the phone's own letters. In AndroidManifest.xml inside `<application>`:

```xml
<receiver android:name=".WaterWidget" android:exported="false" android:label="Water today">
    <intent-filter>
        <action android:name="android.appwidget.action.APPWIDGET_UPDATE" />
        <action android:name="android.intent.action.DATE_CHANGED" />
    </intent-filter>
    <meta-data android:name="android.appwidget.provider" android:resource="@xml/water_widget" />
</receiver>
```

### res/xml/water_widget.xml
{{res/xml/water_widget.xml}}

### res/layout/water_widget.xml
{{res/layout/water_widget.xml}}

{{src/forge/app/WaterWidget.java}}
