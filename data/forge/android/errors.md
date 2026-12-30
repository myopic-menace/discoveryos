## package androidx|package com.google|package kotlin
There are no libraries, only Android's own classes. Activity is `android.app.Activity`, dialogs `android.app.AlertDialog`, lists `ListView` with a `BaseAdapter`, files for other apps the topic "photos".
## local variables referenced from
A value used in a lambda must never change. Copy it first: `int n = i;` and use `n`.
## unreported exception
Put the call in `try { ... } catch (IOException e) { ... }` and tell the person in plain words what didn't work.
## R.id|R.layout|R.drawable|R.color|R.string|R.font
`R` only knows what is in `res/`: the file `res/drawable/ic_add.xml` is `R.drawable.ic_add`. Views made in Java need no id, keep them in a field.
## NetworkOnMainThreadException
The internet only in the background: `work.execute(() -> { ...; runOnUiThread(() -> show()); })`, as in the topic "internet".
## CalledFromWrongThreadException|Only the original thread
Views change only on the screen's thread: `runOnUiThread(() -> ...)`.
## FLAG_IMMUTABLE|FLAG_MUTABLE
Every `PendingIntent` needs `PendingIntent.FLAG_IMMUTABLE` as its last argument.
## RECEIVER_EXPORTED|RECEIVER_NOT_EXPORTED
`registerReceiver(receiver, filter, RECEIVER_NOT_EXPORTED)`.
## MissingForegroundServiceType|ForegroundServiceStart|startForeground
The service needs `android:foregroundServiceType` in AndroidManifest.xml, the permission of that type, and `startForeground` within a few seconds of its start, as in the topic "music".
## Unable to find explicit activity|Unable to start activity|ActivityNotFoundException
Every activity, service and receiver stands in AndroidManifest.xml as `.Name`. For another app's window catch `ActivityNotFoundException`.
## no such table|no such column
The database was made before the change. Raise the version in `Store` and add the table or column in `onUpgrade`.
## already has a parent
A view can only be in one place. Make a new one each time the screen is drawn.
## doesn't fit in its height|is cut short
Give it `WRAP_CONTENT` as its height and no `setMaxLines`, so big letters fit too.
## symbol: class|symbol:   class| does not exist|variable super
An import is missing at the top of that file (`does not override` and `cannot be converted to Context` come from the same). Use whole packages: `import android.app.*; import android.content.*; import android.os.*; import android.view.*; import android.widget.*; import java.util.*;`. `Notification`, `Activity`, `AlertDialog` are in `android.app`, `Settings` in `android.provider`, `PackageManager` in `android.content.pm`, `DateFormat` in `android.text.format`.
