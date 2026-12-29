import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
import org.junit.Test;
import org.junit.runner.*;
import org.junit.runner.notification.Failure;
import org.robolectric.*;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.*;
import org.robolectric.shadows.ShadowLooper;

/**
 * Opens the app as a phone would and draws what it shows, without a phone:
 * OUT.png [--tap WORDS]... [--dark] [--large]. Each tap gives one more
 * picture, OUT-2.png and on. Every line it means to say starts with "LOOK ".
 */
public class LookMain {
    static String[] args;

    public static void main(String[] a) {
        args = a;
        System.setProperty("look.args", String.join("\n", a));
        Result r = new JUnitCore().run(Screens.class);
        for (Failure f : r.getFailures()) say(crash(f.getException()));
        System.out.flush();
        System.exit(r.wasSuccessful() ? 0 : 1);
    }

    static void say(String s) { for (String l : s.split("\n")) System.out.println("LOOK " + l); }

    /** The crash as the phone's log has it, only the app's own lines. */
    static String crash(Throwable t) {
        while (t.getCause() != null && (t instanceof java.lang.reflect.InvocationTargetException || t.getClass() == RuntimeException.class)) t = t.getCause();
        StringBuilder b = new StringBuilder("It crashed: " + t);
        String pack = System.getProperty("look.pack");
        for (Throwable c = t; c != null; c = c.getCause()) {
            if (c != t) b.append("\ncaused by: ").append(c);
            for (StackTraceElement e : c.getStackTrace()) if (e.getClassName().startsWith(pack)) b.append("\n  at ").append(e.getFileName()).append(":").append(e.getLineNumber()).append(" in ").append(e.getMethodName());
        }
        return b.toString();
    }

    @RunWith(RobolectricTestRunner.class)
    @Config(sdk = 36, qualifiers = "w412dp-h915dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    public static class Screens {
        @Test public void open() throws Exception {
            List<String> a = new ArrayList<>(Arrays.asList(System.getProperty("look.args").split("\n")));
            if (a.remove("--dark")) RuntimeEnvironment.setQualifiers("+night");
            if (a.remove("--large")) RuntimeEnvironment.setFontScale(1.3f);
            String out = a.remove(0);
            var app = RuntimeEnvironment.getApplication();
            Intent i = app.getPackageManager().getLaunchIntentForPackage(app.getPackageName());
            if (i == null) throw new IllegalStateException("AndroidManifest.xml has no activity with MAIN and LAUNCHER, so the app can't be opened");
            Class<? extends Activity> first = Class.forName(i.getComponent().getClassName()).asSubclass(Activity.class);
            ActivityController<? extends Activity> c = Robolectric.buildActivity(first, i).setup();
            Activity now = c.get();
            int n = 1;
            picture(now, out);
            for (int k = 0; k + 1 < a.size(); k += 2) {
                if (!a.get(k).equals("--tap")) throw new IllegalArgumentException("not known here: " + a.get(k));
                View root = top(now), v = find(root, a.get(k + 1).toLowerCase(Locale.ROOT));
                if (v == null) { say("There is nothing to tap called \"" + a.get(k + 1) + "\"."); throw new AssertionError("nothing to tap called " + a.get(k + 1)); }
                tap(v);
                ShadowLooper.idleMainLooper(600, java.util.concurrent.TimeUnit.MILLISECONDS);
                Intent next = Shadows.shadowOf(now).getNextStartedActivity();
                if (next != null && next.getComponent() != null && next.getComponent().getPackageName().equals(app.getPackageName()))
                    now = Robolectric.buildActivity(Class.forName(next.getComponent().getClassName()).asSubclass(Activity.class), next).setup().get();
                else if (next != null) say("It opens something outside the app: " + next.getAction());
                picture(now, out.replaceAll("\\.png$", "") + "-" + (++n) + ".png");
            }
        }

        /** The newest window: a dialog when one is open. */
        static View top(Activity a) {
            var d = org.robolectric.shadows.ShadowDialog.getLatestDialog();
            return d != null && d.isShowing() && d.getWindow() != null ? d.getWindow().getDecorView() : a.getWindow().getDecorView();
        }

        static View find(View v, String words) {
            if (v.getVisibility() != View.VISIBLE) return null;
            String t = words(v).toLowerCase(Locale.ROOT);
            if (v instanceof ViewGroup g) for (int i = g.getChildCount() - 1; i >= 0; i--) { View f = find(g.getChildAt(i), words); if (f != null) return f; }
            return t.equals(words) || t.contains(words) ? v : null;
        }

        static String words(View v) {
            String s = v instanceof TextView t ? (t.length() > 0 ? t.getText() : t.getHint() == null ? "" : t.getHint()).toString() : "";
            return s.isEmpty() && v.getContentDescription() != null ? v.getContentDescription().toString() : s;
        }

        static void tap(View v) {
            for (View p = v; p != null; p = p.getParent() instanceof View q ? q : null) {
                if (p.getParent() instanceof AdapterView<?> l) { int at = l.getPositionForView(p); l.performItemClick(p, at, l.getItemIdAtPosition(at)); return; }
                if (p.isClickable()) { p.performClick(); return; }
            }
            say("\"" + words(v) + "\" can't be tapped: nothing happens there.");
        }

        static void picture(Activity a, String to) throws Exception {
            ShadowLooper.idleMainLooper(1200, java.util.concurrent.TimeUnit.MILLISECONDS);
            View under = a.getWindow().getDecorView(), top = top(a);
            Bitmap b = Bitmap.createBitmap(Math.max(1, under.getWidth()), Math.max(1, under.getHeight()), Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            c.drawColor(a.getResources().getConfiguration().isNightModeActive() ? 0xff000000 : 0xffffffff);
            under.draw(c);
            if (top != under) { c.drawColor(0x99000000); c.translate((under.getWidth() - top.getWidth()) / 2f, (under.getHeight() - top.getHeight()) / 2f); top.draw(c); }
            try (OutputStream o = new FileOutputStream(to)) { b.compress(Bitmap.CompressFormat.PNG, 100, o); }
            say(to + " " + a.getClass().getSimpleName() + (top != under ? ", a dialog" : ""));
            if (list(top, 0) == 0) say("The screen is empty.");
        }

        /** What is on the screen in words, with what looks wrong. */
        static int list(View v, int depth) {
            if (v.getVisibility() != View.VISIBLE) return 0;
            int n = 0;
            float dp = v.getResources().getDisplayMetrics().density;
            String w = words(v).replace("\n", " / "), kind = v.getClass().getSimpleName();
            boolean web = v instanceof android.webkit.WebView;
            if (!w.isEmpty() || web || v instanceof ImageView) {
                n++;
                StringBuilder wrong = new StringBuilder();
                if (v instanceof TextView t && t.getLayout() != null) {
                    int last = t.getLayout().getLineCount() - 1;
                    if (last >= 0 && t.getLayout().getEllipsisCount(last) > 0) wrong.append(", its words are cut short");
                    else if (t.getLayout().getHeight() > t.getHeight() - t.getCompoundPaddingTop() - t.getCompoundPaddingBottom() + dp && !(t instanceof EditText)) wrong.append(", its words don't fit in its height");
                }
                if (v.getWidth() == 0 || v.getHeight() == 0) wrong.append(", it has no size");
                if (v.isClickable() && v.getHeight() > 0 && Math.min(v.getHeight(), v.getWidth()) < 40 * dp) wrong.append(", small for a finger");
                say("  " + kind + (w.isEmpty() ? "" : " \"" + (w.length() > 80 ? w.substring(0, 80) + "..." : w) + "\"") + (web ? " (a web page, not drawn here)" : "") + (v.isClickable() ? ", can be tapped" : "") + wrong);
            }
            if (v instanceof ViewGroup g && !web) for (int i = 0; i < g.getChildCount(); i++) n += list(g.getChildAt(i), depth + 1);
            return n;
        }
    }
}
