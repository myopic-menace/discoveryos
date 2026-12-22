package app.discovery.shell;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Build;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Calendar;

/** Reminders a page set. They are kept, so they come back after a restart or an update. */
public class Reminders extends BroadcastReceiver {
    private static final String KEPT = "reminders";

    private static SharedPreferences kept(Context c) {
        return c.getSharedPreferences(KEPT, Context.MODE_PRIVATE);
    }

    static void set(Context c, String id, String title, String text, long at, boolean daily) {
        try {
            if (daily) {
                at = next(at);
            }
            kept(c).edit().putString(id, new JSONObject().put("title", title).put("text", text).put("at", at).put("daily", daily).toString()).apply();
            AlarmManager alarms = c.getSystemService(AlarmManager.class);
            if (Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()) {
                alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring(c, id));
            } else {
                alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring(c, id));
            }
        } catch (JSONException e) {
            // Nothing in it can fail to be written.
        }
    }

    static void cancel(Context c, String id) {
        kept(c).edit().remove(id).apply();
        c.getSystemService(AlarmManager.class).cancel(ring(c, id));
        c.getSystemService(NotificationManager.class).cancel(id, 1);
    }

    /** The same time of day, still to come, across daylight saving changes. */
    private static long next(long at) {
        Calendar k = Calendar.getInstance();
        k.setTimeInMillis(at);
        long now = System.currentTimeMillis();
        if (now - at > 3 * 86_400_000L) {
            Calendar t = Calendar.getInstance();
            t.set(Calendar.HOUR_OF_DAY, k.get(Calendar.HOUR_OF_DAY));
            t.set(Calendar.MINUTE, k.get(Calendar.MINUTE));
            t.set(Calendar.SECOND, 0);
            k = t;
        }
        while (k.getTimeInMillis() <= now) {
            k.add(Calendar.DAY_OF_MONTH, 1);
        }
        return k.getTimeInMillis();
    }

    private static PendingIntent ring(Context c, String id) {
        Intent i = new Intent(c, Reminders.class).setData(Uri.fromParts("reminder", id, null));
        return PendingIntent.getBroadcast(c, 0, i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    @Override
    public void onReceive(Context c, Intent i) {
        if (i.getData() == null || !"reminder".equals(i.getData().getScheme())) {
            // Started again, or updated: alarms are gone, so set them anew.
            for (String id : new ArrayList<>(kept(c).getAll().keySet())) {
                again(c, id, false);
            }
            return;
        }
        again(c, i.getData().getSchemeSpecificPart(), true);
    }

    private static void again(Context c, String id, boolean due) {
        String s = kept(c).getString(id, null);
        if (s == null) {
            return;
        }
        try {
            JSONObject o = new JSONObject(s);
            long at = o.getLong("at");
            boolean daily = o.getBoolean("daily");
            // One that came due while the phone was off still shows.
            if (due || at <= System.currentTimeMillis()) {
                show(c, id, o.getString("title"), o.getString("text"));
                if (!daily) {
                    kept(c).edit().remove(id).apply();
                    return;
                }
            }
            set(c, id, o.getString("title"), o.getString("text"), at, daily);
        } catch (JSONException e) {
            kept(c).edit().remove(id).apply();
        }
    }

    private static void show(Context c, String id, String title, String text) {
        NotificationManager m = c.getSystemService(NotificationManager.class);
        m.createNotificationChannel(new NotificationChannel(KEPT, "Reminders", NotificationManager.IMPORTANCE_HIGH));
        Intent open = new Intent(c, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        m.notify(id, 1, new Notification.Builder(c, KEPT)
                .setSmallIcon(app.discovery.placeholder.R.drawable.bell)
                .setContentTitle(title)
                .setContentText(text)
                .setStyle(new Notification.BigTextStyle().bigText(text))
                .setAutoCancel(true)
                .setContentIntent(PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .build());
    }
}
