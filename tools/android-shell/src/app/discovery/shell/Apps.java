package app.discovery.shell;

import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.text.Collator;
import java.util.ArrayList;
import java.util.List;

/** The apps on the phone, for an app that is the home screen. */
final class Apps {
    private static BroadcastReceiver changes;

    private Apps() {
    }

    static JSONArray all(Context c) throws JSONException {
        PackageManager m = c.getPackageManager();
        List<JSONObject> l = new ArrayList<>();
        for (ResolveInfo r : m.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)) {
            if (r.activityInfo.packageName.equals(c.getPackageName())) {
                continue;
            }
            String id = r.activityInfo.packageName + "/" + r.activityInfo.name;
            l.add(new JSONObject().put("id", id).put("name", String.valueOf(r.loadLabel(m))).put("icon", "https://" + Page.HOST + "/app/" + Uri.encode(id)));
        }
        Collator by = Collator.getInstance();
        l.sort((a, b) -> by.compare(a.optString("name"), b.optString("name")));
        return new JSONArray(l);
    }

    static Bitmap icon(Context c, String id) throws IOException {
        String[] p = id.split("/");
        try {
            Drawable d = c.getPackageManager().getActivityIcon(new ComponentName(p[0], p[1]));
            Bitmap b = Bitmap.createBitmap(192, 192, Bitmap.Config.ARGB_8888);
            d.setBounds(0, 0, 192, 192);
            d.draw(new Canvas(b));
            return b;
        } catch (PackageManager.NameNotFoundException | RuntimeException e) {
            throw new IOException(e);
        }
    }

    static boolean open(Main on, String id) throws Calls.Said {
        String[] p = id.split("/");
        try {
            Intent i = p.length > 1 ? new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setComponent(new ComponentName(p[0], p[1])) : on.getPackageManager().getLaunchIntentForPackage(p[0]);
            on.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED));
            return true;
        } catch (RuntimeException e) {
            throw new Calls.Said("That app is not on the phone.");
        }
    }

    /** Tell the page when an app is added or removed. */
    static void watch(Main on) {
        if (on == null || changes != null) {
            return;
        }
        changes = new BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent i) {
                if (Page.shown != null && !i.getBooleanExtra(Intent.EXTRA_REPLACING, false)) {
                    Page.shown.tell("apps", null);
                }
            }
        };
        IntentFilter f = new IntentFilter(Intent.ACTION_PACKAGE_ADDED);
        f.addAction(Intent.ACTION_PACKAGE_REMOVED);
        f.addAction(Intent.ACTION_PACKAGE_CHANGED);
        f.addDataScheme("package");
        on.registerReceiver(changes, f);
    }

    static void forget(Main on) {
        if (changes != null) {
            try {
                on.unregisterReceiver(changes);
            } catch (IllegalArgumentException e) {
                // It belonged to an earlier one.
            }
            changes = null;
        }
    }

    /** Was this app made to be a home screen at all? */
    static boolean canBeHome(Context c) {
        return !c.getPackageManager().queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).setPackage(c.getPackageName()), 0).isEmpty();
    }

    static boolean isHome(Context c) {
        ResolveInfo r = c.getPackageManager().resolveActivity(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), PackageManager.MATCH_DEFAULT_ONLY);
        return r != null && r.activityInfo.packageName.equals(c.getPackageName());
    }
}
