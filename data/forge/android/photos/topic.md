---
title: Photos from the camera or the phone
when: photo*, camera*, picture*, image, gallery, take a picture, album, scan
ready: src/forge/app/Files.java
---
`Files.java` is there already: it lends one file to another app. In AndroidManifest.xml inside `<application>`: `<provider android:name=".Files" android:authorities="${applicationId}.files" android:exported="false" android:grantUriPermissions="true" />`

{{src/forge/app/MainActivity.java}}
