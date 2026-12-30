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
import android.media.AudioAttributes;
import android.provider.Settings;

// <part>
/** A countdown the phone itself keeps: it rings on time with the app closed and the screen off. */
public class Ring extends BroadcastReceiver {
    static SharedPreferences kept(Context c) { return c.getSharedPreferences("timer", Context.MODE_PRIVATE); }

    /** What is left, in milliseconds. Never counted: worked out from when it ends. */
    static long left(Context c) {
        long ends = kept(c).getLong("ends", 0);
        return ends > 0 ? Math.max(0, ends - System.currentTimeMillis()) : kept(c).getLong("left", 0);
    }
    static boolean runs(Context c) { return kept(c).getLong("ends", 0) > System.currentTimeMillis(); }

    static void start(Context c, long ms) {
        long ends = System.currentTimeMillis() + ms;
        kept(c).edit().putLong("ends", ends).putLong("left", 0).apply();
        AlarmManager a = c.getSystemService(AlarmManager.class);
        // To the second. Only for what the person set to a time themselves: for anything else see "reminders".
        if (a.canScheduleExactAlarms()) a.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, ends, ring(c)); else a.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, ends, ring(c));
        // The phone counts the seconds in the notification.
        c.getSystemService(NotificationManager.class).notify(1, note(c, "running", NotificationManager.IMPORTANCE_LOW).setContentTitle("Egg timer").setUsesChronometer(true).setChronometerCountDown(true).setWhen(ends).setShowWhen(true).setOngoing(true).build());
    }

    static void pause(Context c) { long l = left(c); stop(c); kept(c).edit().putLong("left", l).apply(); }

    static void stop(Context c) {
        c.getSystemService(AlarmManager.class).cancel(ring(c));
        c.getSystemService(NotificationManager.class).cancel(1);
        kept(c).edit().clear().apply();
    }

    private static PendingIntent ring(Context c) { return PendingIntent.getBroadcast(c, 1, new Intent(c, Ring.class), PendingIntent.FLAG_IMMUTABLE); }

    private static Notification.Builder note(Context c, String kind, int loud) {
        NotificationChannel ch = new NotificationChannel(kind, kind.equals("done") ? "Time is up" : "Running timer", loud);
        if (kind.equals("done")) { // the alarm sound, also when notifications are quiet
            ch.setSound(Settings.System.DEFAULT_ALARM_ALERT_URI, new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build());
            ch.enableVibration(true);
        }
        c.getSystemService(NotificationManager.class).createNotificationChannel(ch);
        return new Notification.Builder(c, kind).setSmallIcon(R.drawable.ic_clock).setContentIntent(PendingIntent.getActivity(c, 2, new Intent(c, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_IMMUTABLE));
    }

    @Override public void onReceive(Context c, Intent i) {
        stop(c);
        Notification n = note(c, "done", NotificationManager.IMPORTANCE_HIGH).setContentTitle("Your egg is ready").setCategory(Notification.CATEGORY_ALARM).setAutoCancel(true).build();
        n.flags |= Notification.FLAG_INSISTENT; // rings until it is seen
        c.getSystemService(NotificationManager.class).notify(2, n);
    }
}
// </part>
