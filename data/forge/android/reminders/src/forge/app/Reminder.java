package forge.app;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import java.time.LocalDate;
import java.time.LocalTime;
import java.time.ZonedDateTime;

// <part>
/** A reminder every day at the same time. The phone forgets alarms when it restarts, so this sets it again then. */
public class Reminder extends BroadcastReceiver {
    static SharedPreferences kept(Context c) { return c.getSharedPreferences("reminder", Context.MODE_PRIVATE); }

    /** Minutes after midnight, or -1 when it is off. */
    static int at(Context c) { return kept(c).getInt("at", -1); }

    static void set(Context c, int minutes) { kept(c).edit().putInt("at", minutes).apply(); plan(c); }

    /** The next time it is so many minutes after midnight here. Right also when the clocks change. */
    static ZonedDateTime next(ZonedDateTime now, int minutes) {
        LocalTime t = LocalTime.of(minutes / 60, minutes % 60);
        ZonedDateTime today = ZonedDateTime.of(LocalDate.from(now), t, now.getZone());
        return today.isAfter(now) ? today : ZonedDateTime.of(LocalDate.from(now).plusDays(1), t, now.getZone());
    }

    static void plan(Context c) {
        AlarmManager alarms = c.getSystemService(AlarmManager.class);
        var ring = PendingIntent.getBroadcast(c, 1, new Intent(c, Reminder.class).setAction("ring"), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        alarms.cancel(ring);
        // Within a few minutes, also when the phone sleeps. Needs no permission, unlike setExact.
        if (at(c) >= 0) alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next(ZonedDateTime.now(), at(c)).toInstant().toEpochMilli(), ring);
    }

    @Override public void onReceive(Context c, Intent i) {
        plan(c); // the next one
        if (!"ring".equals(i.getAction())) return; // the phone restarted, or its clock changed
        show(c, "Time to read", "A few pages before bed?");
    }

    static void show(Context c, String title, String words) {
        NotificationManager m = c.getSystemService(NotificationManager.class);
        m.createNotificationChannel(new NotificationChannel("daily", "Daily reminder", NotificationManager.IMPORTANCE_DEFAULT));
        var open = PendingIntent.getActivity(c, 2, new Intent(c, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_IMMUTABLE);
        m.notify(1, new Notification.Builder(c, "daily").setSmallIcon(R.drawable.ic_bell).setContentTitle(title).setContentText(words)
            .setContentIntent(open).setAutoCancel(true).build()); // shows nothing when notifications aren't allowed
    }
}
// </part>
