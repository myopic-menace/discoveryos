package app.discovery.shell;

import android.app.AlarmManager;
import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.widget.RemoteViews;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.Calendar;

import app.discovery.placeholder.R;

/**
 * The home screen widget. The page says what is on it (Phone.widget) and that
 * is kept, so it is there after a restart. A button runs the page unseen for a
 * moment. Just after midnight, and as often as the page asked, it is filled in
 * again.
 */
public class Widget extends AppWidgetProvider {
    private static final String PRESS = "app.discovery.PRESS";
    private static final int[] LINES = {R.id.line1, R.id.line2, R.id.line3, R.id.line4, R.id.line5, R.id.line6, R.id.line7, R.id.line8};
    private static final int[] BUTTONS = {R.id.button1, R.id.button2, R.id.button3, R.id.button4};
    private static final int[] PLATES = {R.id.plate1, R.id.plate2, R.id.plate3, R.id.plate4};
    private static final int[] WORDS = {R.id.word1, R.id.word2, R.id.word3, R.id.word4};

    private static File kept(Context c) {
        return new File(c.getFilesDir(), "widget.json");
    }

    private static JSONObject what(Context c) {
        try {
            return new JSONObject(Kept.read(kept(c)));
        } catch (IOException | JSONException e) {
            return new JSONObject();
        }
    }

    static void fill(Context c, JSONObject w) throws IOException {
        Kept.write(kept(c), w.toString());
        draw(c);
        again(c);
    }

    private static int[] ids(Context c) {
        return AppWidgetManager.getInstance(c).getAppWidgetIds(new ComponentName(c, Widget.class));
    }

    private static void draw(Context c) {
        JSONObject w = what(c);
        AppWidgetManager m = AppWidgetManager.getInstance(c);
        for (int id : ids(c)) {
            m.updateAppWidget(id, look(c, w, m.getAppWidgetOptions(id)));
        }
    }

    static boolean add(Context c) {
        AppWidgetManager m = AppWidgetManager.getInstance(c);
        return m.isRequestPinAppWidgetSupported() && m.requestPinAppWidget(new ComponentName(c, Widget.class), null, null);
    }

    private static int color(String s, int or) {
        try {
            return Color.parseColor(s.trim());
        } catch (IllegalArgumentException e) {
            return or;
        }
    }

    private static PendingIntent press(Context c, String id, boolean open) {
        Uri u = Uri.fromParts("press", id, null);
        int f = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
        return open ? PendingIntent.getActivity(c, 0, new Intent().setClassName(c, "app.discovery.shell.Press").setData(u).putExtra("press", id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), f)
                : PendingIntent.getBroadcast(c, 0, new Intent(c, Widget.class).setAction(PRESS).setData(u).addFlags(Intent.FLAG_RECEIVER_FOREGROUND), f);
    }

    private static void words(RemoteViews v, int id, String text, int color) {
        v.setViewVisibility(id, text.isEmpty() ? View.GONE : View.VISIBLE);
        v.setTextViewText(id, text);
        v.setTextColor(id, color);
    }

    private static RemoteViews look(Context c, JSONObject w, Bundle size) {
        RemoteViews v = new RemoteViews(c.getPackageName(), R.layout.widget);
        int back = color(w.optString("color"), Color.WHITE) | 0xff000000;
        int ink = Color.luminance(back) > 0.4 ? 0xff1c1b1f : Color.WHITE;
        v.setInt(R.id.back, "setColorFilter", back);
        v.setOnClickPendingIntent(android.R.id.background, PendingIntent.getActivity(c, 0, new Intent(c, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE));

        // What fits: the least important goes first when the widget is made small.
        int high = size == null ? 0 : size.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT);
        float scale = Math.max(1, c.getResources().getConfiguration().fontScale);
        float room = (high <= 0 ? 160 : high) - 24;
        String number = w.isNull("number") ? "" : w.optString("number");
        String title = w.isNull("title") ? "" : w.optString("title");
        if (w.length() == 0) {
            title = "Open the app to fill this in";
        }
        JSONArray buttons = w.optJSONArray("buttons") == null ? new JSONArray() : w.optJSONArray("buttons");
        boolean pressable = buttons.length() > 0 && room >= 40;
        room -= pressable ? 46 : 0;
        boolean counted = !number.isEmpty() && room >= 36 * scale;
        room -= counted ? 42 * scale : 0;
        boolean named = !title.isEmpty() && room >= 18 * scale;
        room -= named ? 22 * scale : 0;
        double part = w.optDouble("progress", -1);
        boolean bar = part >= 0 && room >= 10;
        room -= bar ? 12 : 0;

        words(v, R.id.title, named ? title : "", ink);
        words(v, R.id.number, counted ? number : "", ink);
        v.setViewVisibility(R.id.track, bar ? View.VISIBLE : View.GONE);
        if (bar) {
            v.setProgressBar(ink == Color.WHITE ? R.id.pale : R.id.dark, 1000, (int) (1000 * Math.min(1, part)), false);
            v.setViewVisibility(R.id.pale, ink == Color.WHITE ? View.VISIBLE : View.GONE);
            v.setViewVisibility(R.id.dark, ink == Color.WHITE ? View.GONE : View.VISIBLE);
        }

        String picture = w.optString("picture");
        Bitmap b = picture.startsWith("data:image/") && room >= 40 ? Serve.data(picture) : null;
        // Android takes only so much picture at once.
        if (b != null && b.getWidth() * (long) b.getHeight() > 500_000) {
            float s = (float) Math.sqrt(500_000.0 / (b.getWidth() * (double) b.getHeight()));
            b = Bitmap.createScaledBitmap(b, Math.max(1, Math.round(b.getWidth() * s)), Math.max(1, Math.round(b.getHeight() * s)), true);
        }
        v.setViewVisibility(R.id.picture, b == null ? View.GONE : View.VISIBLE);
        if (b != null) {
            v.setImageViewBitmap(R.id.picture, b);
            room -= 60;
        }

        JSONArray lines = w.optJSONArray("lines") == null ? new JSONArray() : w.optJSONArray("lines");
        for (int i = 0; i < LINES.length; i++) {
            Object l = lines.opt(i);
            JSONObject o = l instanceof JSONObject ? (JSONObject) l : null;
            boolean tap = o != null && !o.optString("id").isEmpty();
            float tall = (tap ? 34 : 22) * scale;
            String text = l == null || l == JSONObject.NULL ? "" : o != null ? o.optString("text") : String.valueOf(l);
            if (room < tall * 0.85) {
                text = "";
            }
            if (!text.isEmpty()) {
                room -= tall;
                if (o != null && o.has("done")) {
                    text = (o.optBoolean("done") ? "\u2713  " : "\u25cb  ") + text;
                }
            }
            words(v, LINES[i], text, ink);
            int pad = (int) ((tap ? 6 : 1) * c.getResources().getDisplayMetrics().density);
            v.setViewPadding(LINES[i], 0, pad, 0, pad);
            if (tap) {
                v.setOnClickPendingIntent(LINES[i], press(c, o.optString("id"), o.optBoolean("open")));
            }
        }

        v.setViewVisibility(R.id.buttons, pressable ? View.VISIBLE : View.GONE);
        for (int i = 0; i < BUTTONS.length; i++) {
            JSONObject o = buttons.optJSONObject(i);
            v.setViewVisibility(BUTTONS[i], o == null ? View.GONE : View.VISIBLE);
            if (o != null) {
                v.setInt(PLATES[i], "setColorFilter", ink);
                v.setInt(PLATES[i], "setImageAlpha", 34);
                v.setTextViewText(WORDS[i], o.optString("text", o.optString("id")));
                v.setTextColor(WORDS[i], ink);
                v.setOnClickPendingIntent(BUTTONS[i], press(c, o.optString("id"), o.optBoolean("open")));
            }
        }
        return v;
    }

    // ---------------------------------------------------------------- time going by

    /** The next time to fill it in: just after midnight, or sooner if the page asked. */
    private static void again(Context c) {
        PendingIntent p = PendingIntent.getBroadcast(c, 0, new Intent(c, Widget.class).setAction(PRESS), PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        AlarmManager a = c.getSystemService(AlarmManager.class);
        if (ids(c).length == 0) {
            a.cancel(p);
            return;
        }
        Calendar k = Calendar.getInstance();
        k.add(Calendar.DAY_OF_MONTH, 1);
        k.set(Calendar.HOUR_OF_DAY, 0);
        k.set(Calendar.MINUTE, 0);
        k.set(Calendar.SECOND, 20);
        long at = k.getTimeInMillis();
        double every = what(c).optDouble("every", 0);
        if (every > 0) {
            at = Math.min(at, System.currentTimeMillis() + (long) (Math.max(15, every) * 60_000));
        }
        a.set(AlarmManager.RTC, at, p);
    }

    @Override
    public void onUpdate(Context c, AppWidgetManager m, int[] ids) {
        draw(c);
        again(c);
    }

    @Override
    public void onAppWidgetOptionsChanged(Context c, AppWidgetManager m, int id, Bundle size) {
        m.updateAppWidget(id, look(c, what(c), size));
    }

    @Override
    public void onReceive(Context c, Intent i) {
        if (!PRESS.equals(i.getAction())) {
            super.onReceive(c, i);
            return;
        }
        String id = i.getData() == null ? "" : i.getData().getSchemeSpecificPart();
        if (id.isEmpty()) {
            again(c);
        }
        PendingResult hold = goAsync();
        Page.press(c, id, hold::finish);
    }
}
