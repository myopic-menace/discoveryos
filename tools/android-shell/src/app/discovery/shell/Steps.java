package app.discovery.shell;

import android.content.Context;
import android.content.SharedPreferences;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.SystemClock;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneId;
import java.time.temporal.ChronoUnit;

/**
 * Steps on phones older than Health Connect. The phone's own counter only says
 * how many since it was started, so each reading is compared with the last one
 * and the difference is spread over the time between.
 */
final class Steps {
    private Steps() {
    }

    static void read(Page p, int id) {
        SensorManager m = p.c.getSystemService(SensorManager.class);
        Sensor s = m.getDefaultSensor(Sensor.TYPE_STEP_COUNTER);
        if (s == null) {
            p.answer(id, false, "This phone doesn't count steps.");
            return;
        }
        boolean[] over = {false};
        SensorEventListener hear = new SensorEventListener() {
            @Override
            public void onSensorChanged(SensorEvent e) {
                if (!over[0]) {
                    over[0] = true;
                    m.unregisterListener(this);
                    count(p.c, (long) e.values[0]);
                    tell(p, id);
                }
            }

            @Override
            public void onAccuracyChanged(Sensor x, int a) {
                // It counts steps all the same.
            }
        };
        m.registerListener(hear, s, SensorManager.SENSOR_DELAY_UI);
        // Nothing comes until the first step after a restart.
        Page.UI.postDelayed(() -> {
            if (!over[0]) {
                over[0] = true;
                m.unregisterListener(hear);
                tell(p, id);
            }
        }, 2500);
    }

    private static void count(Context c, long total) {
        SharedPreferences k = c.getSharedPreferences("steps", Context.MODE_PRIVATE);
        long now = System.currentTimeMillis(), boot = now - SystemClock.elapsedRealtime();
        long last = k.getLong("total", -1), at = k.getLong("at", now);
        SharedPreferences.Editor e = k.edit().putLong("total", total).putLong("at", now);
        // The first time there is no knowing when the steps were made.
        if (last >= 0) {
            boolean again = total < last || at < boot;
            long more = again ? total : total - last, from = again ? Math.max(at, boot) : at;
            ZoneId z = ZoneId.systemDefault();
            for (long t = from; t < now; ) {
                LocalDate day = Instant.ofEpochMilli(t).atZone(z).toLocalDate();
                long end = Math.min(now, day.plusDays(1).atStartOfDay(z).toInstant().toEpochMilli());
                String d = "day " + day;
                long part = Math.round((double) more * (end - t) / (now - from));
                e.putLong(d, k.getLong(d, 0) + part);
                t = end;
            }
        }
        e.apply();
    }

    private static void tell(Page p, int id) {
        SharedPreferences k = p.c.getSharedPreferences("steps", Context.MODE_PRIVATE);
        LocalDate today = LocalDate.now();
        try {
            JSONArray all = new JSONArray();
            for (String d : new java.util.TreeSet<>(k.getAll().keySet())) {
                if (d.startsWith("day ") && ChronoUnit.DAYS.between(LocalDate.parse(d.substring(4)), today) < 30) {
                    all.put(new JSONObject().put("date", d.substring(4)).put("steps", k.getLong(d, 0)));
                }
            }
            p.answer(id, true, new JSONObject().put("today", k.getLong("day " + today, 0)).put("days", all));
        } catch (JSONException e) {
            p.answer(id, false, "The steps could not be read.");
        }
    }
}
