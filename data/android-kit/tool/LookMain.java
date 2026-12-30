import android.app.*;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import org.junit.Test;
import org.junit.runner.*;
import org.junit.runner.notification.Failure;
import org.robolectric.*;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.*;
import org.robolectric.shadows.ShadowLooper;

/**
 * Opens the app as a phone would, uses it, and draws what it then shows,
 * without a phone: PIC.png [--dark] [--large] [-- STEP...]. The steps are
 * those of the Rust kit's starter, in order:
 *   "press Add"          what says Add ("press Edit #2": the second)
 *   "press (icon 1)"     a button without words, by the name it is listed with
 *   "fill Name = Milk"   the field that says Name, or the one under it ("fill 1 = Milk": the first)
 *   "key Back"           back, or "key Enter" in the field filled last
 * Then come the words on the screen, one a line, and after a ! what looks
 * wrong. Every line meant for the caller starts with "LOOK " (Kit.look).
 */
public class LookMain {
    public static void main(String[] a) {
        // By a setting, because Robolectric loads this class a second time.
        System.setProperty("look.args", String.join("\n", a));
        Result r = new JUnitCore().run(Screens.class);
        for (Failure f : r.getFailures()) say(crash(f.getException()));
        System.out.flush();
        System.exit(r.wasSuccessful() ? 0 : 1);
    }

    static void say(String s) { for (String l : s.split("\n")) System.out.println("LOOK " + l); }

    /** The crash as the phone's log has it, only the app's own lines. */
    static String crash(Throwable t) {
        if (t.getClass().getName().equals(Stuck.class.getName())) return t.getMessage(); // Robolectric's own copy of it
        while (t.getCause() != null && (t instanceof java.lang.reflect.InvocationTargetException || t.getClass() == RuntimeException.class)) t = t.getCause();
        StringBuilder b = new StringBuilder("It crashed: " + t);
        String pack = System.getProperty("look.pack");
        for (Throwable c = t; c != null; c = c.getCause()) {
            if (c != t) b.append("\ncaused by: ").append(c);
            for (StackTraceElement e : c.getStackTrace()) if (e.getClassName().startsWith(pack)) b.append("\n  at ").append(e.getFileName()).append(":").append(e.getLineNumber()).append(" in ").append(e.getMethodName());
        }
        return b.toString();
    }

    /** A step that couldn't be done: the person's list is wrong, or the app. */
    static class Stuck extends RuntimeException { Stuck(String m) { super(m); } }

    @RunWith(RobolectricTestRunner.class)
    @Config(sdk = 36, qualifiers = "w412dp-h915dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    public static class Screens {
        /** An open screen, and what the one before asked it for (-1: nothing). */
        record Open(ActivityController<? extends Activity> c, int asked, Intent with) {}
        final Deque<Open> open = new ArrayDeque<>();
        EditText filled;

        @Test public void open() throws Exception {
            List<String> a = new ArrayList<>(List.of(System.getProperty("look.args").split("\n"))), steps = List.of();
            int cut = a.indexOf("--");
            if (cut >= 0) { steps = List.copyOf(a.subList(cut + 1, a.size())); a = new ArrayList<>(a.subList(0, cut)); }
            if (a.remove("--dark")) RuntimeEnvironment.setQualifiers("+night");
            if (a.remove("--large")) RuntimeEnvironment.setFontScale(1.3f);
            if (a.size() != 1) throw new Stuck("not known here: " + a.subList(1, a.size()) + ". Steps go after --");
            var app = RuntimeEnvironment.getApplication();
            Intent i = app.getPackageManager().getLaunchIntentForPackage(app.getPackageName());
            if (i == null) throw new Stuck("AndroidManifest.xml has no activity with MAIN and LAUNCHER, so the app can't be opened");
            start(i, -1);
            settle();
            for (String s : steps) {
                try { step(s); settle(); }
                catch (Stuck e) { throw new Stuck("\"" + s + "\": " + e.getMessage()); }
                catch (Throwable e) { say("This went wrong at the step \"" + s + "\"."); throw e; }
                if (open.isEmpty()) { say("(the app is closed)"); return; }
            }
            picture(a.get(0));
        }

        Activity now() { return open.peek().c.get(); }

        void start(Intent i, int asked) throws Exception {
            var kind = Class.forName(i.getComponent().getClassName()).asSubclass(Activity.class);
            if (!open.isEmpty()) open.peek().c.pause();
            var c = Robolectric.buildActivity(kind, i);
            Open before = open.peek();
            open.push(new Open(c, asked, i));
            c.setup();
            if (before != null) before.c.stop();
        }

        /** Lets the app finish what it began: other screens it opens or closes, and its animations. */
        void settle() throws Exception {
            var app = RuntimeEnvironment.getApplication();
            for (int k = 0; k < 20 && !open.isEmpty(); k++) {
                ShadowLooper.idleMainLooper(600, TimeUnit.MILLISECONDS);
                Activity a = now();
                var next = Shadows.shadowOf(a).getNextStartedActivityForResult();
                if (next != null && next.intent.getComponent() == null) {
                    var to = app.getPackageManager().resolveActivity(next.intent, 0);
                    if (to != null && to.activityInfo.packageName.equals(app.getPackageName())) next.intent.setClassName(app, to.activityInfo.name);
                }
                if (next != null && next.intent.getComponent() != null && next.intent.getComponent().getPackageName().equals(app.getPackageName())) start(next.intent, next.requestCode);
                else if (next != null) say("(it opens something outside the app: " + next.intent.getAction() + ")");
                else if (a.isFinishing()) {
                    Open gone = open.pop();
                    var said = Shadows.shadowOf(a);
                    gone.c.pause().stop().destroy();
                    if (open.isEmpty()) return;
                    var back = open.peek();
                    back.c.restart().start();
                    if (gone.asked >= 0) Shadows.shadowOf(back.c.get()).receiveResult(gone.with, said.getResultCode(), said.getResultIntent());
                    back.c.resume();
                } else return;
            }
        }

        void step(String s) {
            String[] w = s.strip().split(" ", 2);
            String rest = w.length > 1 ? w[1].strip() : "";
            switch (w[0]) {
                case "press" -> {
                    var m = Pattern.compile("(.*) #(\\d+)").matcher(rest);
                    boolean many = m.matches();
                    String words = many ? m.group(1).strip() : rest;
                    int nth = many ? Math.max(1, Integer.parseInt(m.group(2))) : 1;
                    var seen = seen();
                    var found = seen.stream().filter(x -> x.words.equals(words)).toList();
                    if (found.isEmpty()) found = seen.stream().filter(x -> x.words.equalsIgnoreCase(words)).toList();
                    if (found.size() < nth) throw new Stuck("nothing says \"" + words + "\"" + (nth > 1 ? " " + nth + " times" : "") + ". On the screen: " + said(seen));
                    press(found.get(nth - 1));
                }
                case "fill" -> {
                    int eq = rest.indexOf('=');
                    if (eq < 0) throw new Stuck("write it as: fill Name = words");
                    String which = rest.substring(0, eq).strip();
                    var seen = seen();
                    var fields = seen.stream().filter(x -> x.v instanceof EditText).map(x -> (EditText) x.v).toList();
                    EditText f = null;
                    if (which.matches("\\d+")) { int n = Integer.parseInt(which); if (n >= 1 && n <= fields.size()) f = fields.get(n - 1); }
                    else {
                        for (EditText e : fields) if (f == null && (same(e.getHint(), which) || same(e.getContentDescription(), which) || same(e.getText(), which))) f = e;
                        for (int i = 0; f == null && i < seen.size(); i++) if (same(seen.get(i).words, which))
                            for (int k = i + 1; f == null && k < seen.size(); k++) if (seen.get(k).v instanceof EditText e) f = e;
                    }
                    if (f == null) throw new Stuck("no field \"" + which + "\". The screen has " + fields.size() + " and says: " + said(seen));
                    if (!f.isEnabled()) throw new Stuck("that field can't be written in");
                    f.requestFocus();
                    f.setText(rest.substring(eq + 1).strip());
                    f.setSelection(f.length());
                    filled = f;
                }
                case "key" -> {
                    if (rest.equals("Back") || rest.equals("Escape")) {
                        Dialog d = dialog();
                        if (d != null) d.onBackPressed(); else now().onBackPressed();
                    } else if (rest.equals("Enter") && filled != null) filled.onEditorAction(filled.getImeOptions() & android.view.inputmethod.EditorInfo.IME_MASK_ACTION);
                    else throw new Stuck(rest.equals("Enter") ? "no field was filled before it" : "a phone has no key \"" + rest + "\" here: Back or Enter");
                }
                default -> throw new Stuck("a step starts with press, fill or key");
            }
        }

        static boolean same(CharSequence a, String b) { return a != null && a.toString().strip().replaceAll(":$", "").equalsIgnoreCase(b); }

        void press(Seen s) {
            for (View p = s.v; p != null; p = p.getParent() instanceof View q ? q : null) {
                if (p.getParent() instanceof AdapterView<?> l && !(l instanceof Spinner)) { int at = l.getPositionForView(p); if (l.performItemClick(p, at, l.getItemIdAtPosition(at))) return; }
                if (p.isClickable()) {
                    if (!p.isEnabled()) throw new Stuck("it is switched off, so pressing it does nothing");
                    p.performClick();
                    return;
                }
            }
            throw new Stuck("nothing happens when it is pressed: it isn't a button");
        }

        /** The dialog in front, if there is one. */
        static Dialog dialog() {
            Dialog d = org.robolectric.shadows.ShadowDialog.getLatestDialog();
            return d != null && d.isShowing() && d.getWindow() != null ? d : null;
        }

        View top() { Dialog d = dialog(); return (d != null ? d.getWindow() : now().getWindow()).getDecorView(); }

        record Seen(View v, String words) {}

        List<Seen> seen() { List<Seen> l = new ArrayList<>(); gather(top(), l, new int[1]); return l; }

        static String said(List<Seen> l) { return l.stream().map(Seen::words).collect(Collectors.joining(" | ")); }

        /** Whatever has words, and buttons without any, from top to bottom. */
        static void gather(View v, List<Seen> to, int[] icons) {
            if (v.getVisibility() != View.VISIBLE) return;
            String w = v instanceof TextView t ? (t.length() > 0 ? t.getText() : t.getHint() == null ? "" : t.getHint()).toString() : "";
            if (w.isBlank() && v.getContentDescription() != null) w = v.getContentDescription().toString();
            w = w.strip().replaceAll("\\s*\n\\s*", " ");
            boolean web = v instanceof android.webkit.WebView, group = v instanceof ViewGroup g && !web && g.getChildCount() > 0;
            if (web) w = "(a web page, not drawn here)";
            else if (w.isEmpty() && !group && (v.isClickable() || v instanceof EditText)) w = v instanceof EditText ? "(field)" : "(icon " + ++icons[0] + ")";
            if (!w.isEmpty()) to.add(new Seen(v, w));
            if (v instanceof TextView t && t.getError() != null) to.add(new Seen(v, t.getError().toString()));
            if (group) for (int i = 0; i < ((ViewGroup) v).getChildCount(); i++) gather(((ViewGroup) v).getChildAt(i), to, icons);
        }

        void picture(String to) throws Exception {
            View under = now().getWindow().getDecorView(), top = top();
            Bitmap b = Bitmap.createBitmap(Math.max(1, under.getWidth()), Math.max(1, under.getHeight()), Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            c.drawColor(under.getResources().getConfiguration().isNightModeActive() ? 0xff000000 : 0xffffffff);
            under.draw(c);
            if (top != under) { c.drawColor(0x99000000); c.translate((under.getWidth() - top.getWidth()) / 2f, (under.getHeight() - top.getHeight()) / 2f); top.draw(c); }
            try (OutputStream o = new FileOutputStream(to)) { b.compress(Bitmap.CompressFormat.PNG, 100, o); }
            var seen = seen();
            for (Seen s : seen) say(s.words);
            String toast = org.robolectric.shadows.ShadowToast.getTextOfLatestToast();
            if (toast != null) say("(a short message: " + toast + ")");
            var told = Shadows.shadowOf(now().getSystemService(android.app.NotificationManager.class)).getAllNotifications();
            for (var n : told) say("(a notification: " + n.extras.getCharSequence("android.title") + ")");
            if (seen.isEmpty()) say("! the screen is empty");
            Set<View> done = new HashSet<>();
            for (Seen s : seen) if (done.add(s.v)) wrong(s);
        }

        static void wrong(Seen s) {
            View v = s.v;
            // A page gives a web view its size only once it is drawn.
            if (v instanceof android.webkit.WebView) return;
            float dp = v.getResources().getDisplayMetrics().density;
            String who = "! \"" + (s.words.length() > 60 ? s.words.substring(0, 60) + "\u2026" : s.words) + "\" ";
            if (v.getWidth() == 0 || v.getHeight() == 0) { say(who + "has no size, so nobody sees it"); return; }
            if (v instanceof TextView t && t.getLayout() != null && t.length() > 0) {
                int last = t.getLayout().getLineCount() - 1;
                if (last >= 0 && t.getLayout().getEllipsisCount(last) > 0) say(who + "is cut short");
                else if (!(t instanceof EditText) && t.getLayout().getHeight() > t.getHeight() - t.getCompoundPaddingTop() - t.getCompoundPaddingBottom() + dp) say(who + "doesn't fit in its height");
            }
            if (v.isClickable() && Math.min(v.getHeight(), v.getWidth()) < 40 * dp) say(who + "is small for a finger: make it 48dp or more");
        }
    }
}
