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
import java.util.stream.Stream;
import org.junit.Test;
import org.junit.runner.*;
import org.junit.runner.notification.Failure;
import org.robolectric.*;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.*;
import org.robolectric.annotation.experimental.LazyApplication;
import org.robolectric.shadows.ShadowLooper;

/**
 * Opens the app as a phone would, uses it, and draws what it then shows,
 * without a phone: PIC.png [--dark] [--large] [-- STEP...]. The steps are
 * those of the Rust kit's starter, in order:
 *   "press Add"          what says Add ("press Edit #2": the second)
 *   "press (icon 1)"     a button without words, by the name it is listed with
 *   "fill Name = Milk"   the field that says Name, or the one under it ("fill 1 = Milk": the first)
 *   "home screen"        leaves the app; from then on it's the app's widget that is seen and pressed ("key Back": the app again)
 *   "wait 5 minutes"     the app's clock goes on
 *   "key Back"           back, or "key Enter" in the field filled last
 * Then come the words on the screen, one a line, and after a ! what looks
 * wrong. Every line meant for the caller starts with "LOOK " (Kit.look).
 *
 * In a list of tests (TryMain) there is also:
 *   "see Milk"           Milk is somewhere in what the screen says
 *   "gone Milk"          and there it isn't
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

    /** What the app is doing goes with a picture; a list of tests keeps only what looks wrong. */
    static void tell(String s) { if (System.getProperty("look.how") == null || s.startsWith("!")) say(s); }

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

    /** Draws all widgets of a kind at once as well, the way most apps do it. */
    @org.robolectric.annotation.Implements(android.appwidget.AppWidgetManager.class)
    public static class Widgets extends org.robolectric.shadows.ShadowAppWidgetManager {
        @org.robolectric.annotation.Implementation
        protected void updateAppWidget(android.content.ComponentName kind, android.widget.RemoteViews v) { for (int id : getAppWidgetIds(kind)) updateAppWidget(id, v); }
    }

    @RunWith(RobolectricTestRunner.class)
    @Config(sdk = 36, qualifiers = "w412dp-h915dp-xhdpi", shadows = Widgets.class)
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    @LazyApplication(LazyApplication.LazyLoad.ON)
    public static class Screens {
        /** An open screen, and what the one before asked it for (-1: nothing). */
        record Open(ActivityController<? extends Activity> c, int asked, Intent with) {}
        final Deque<Open> open = new ArrayDeque<>();
        EditText filled;

        @Test public void open() throws Exception {
            List<String> a = new ArrayList<>(List.of(System.getProperty("look.args").split("\n"))), steps = List.of();
            int cut = a.indexOf("--");
            if (cut >= 0) { steps = List.copyOf(a.subList(cut + 1, a.size())); a = new ArrayList<>(a.subList(0, cut)); }
            String how = System.getProperty("look.how");
            boolean many = how != null;
            if (many) {
                a.addAll(List.of(how.split(" ")));
                a.remove("");
                TryMain.startOver();
                String had = System.getProperty("look.had");
                if (!had.isEmpty()) TryMain.copy(java.nio.file.Path.of(had), kept(System.getProperty("look.id")));
            }
            if (a.remove("--dark")) RuntimeEnvironment.setQualifiers("+night");
            if (a.remove("--large")) RuntimeEnvironment.setFontScale(1.3f);
            if (a.size() > 1 || a.isEmpty()) throw new Stuck("not known here: " + a.subList(1, a.size()) + ". Steps go after --");
            var app = RuntimeEnvironment.getApplication();
            allowed(app);
            Intent i = app.getPackageManager().getLaunchIntentForPackage(app.getPackageName());
            if (i == null) throw new Stuck("AndroidManifest.xml has no activity with MAIN and LAUNCHER, so the app can't be opened");
            start(i, -1);
            settle();
            for (String s : steps) {
                System.setProperty("look.at", s);
                if (many && open.isEmpty()) throw new Stuck("the app is closed");
                try { step(s); settle(); }
                catch (Throwable e) {
                    // How it looked when it went wrong; what is wrong with it is said already.
                    if (many && !open.isEmpty()) try { draw(a.get(0)); } catch (Throwable x) { }
                    if (!(e instanceof Stuck stuck)) { tell("This went wrong at the step \"" + s + "\"."); throw e; }
                    throw many ? stuck : new Stuck("\"" + s + "\": " + stuck.getMessage());
                }
                if (open.isEmpty() && !many) { say("(the app is closed)"); return; }
            }
            System.setProperty("look.at", "");
            String keep = System.getProperty("look.keep", "");
            if (keep.isEmpty() && !open.isEmpty()) picture(a.get(0));
            if (!keep.isEmpty()) {
                while (!open.isEmpty()) open.pop().c.close();
                TryMain.copy(app.getDataDir().toPath(), java.nio.file.Path.of(keep));
            }
        }

        Activity now() { return open.peek().c.get(); }

        /** Where Robolectric will put what an app keeps, before there is an app. */
        static java.nio.file.Path kept(String id) { return RuntimeEnvironment.getTempDirectory().createIfNotExists(id + "-dataDir"); }

        void start(Intent i, int asked) throws Exception {
            var kind = Class.forName(i.getComponent().getClassName()).asSubclass(Activity.class);
            if (!open.isEmpty()) open.peek().c.pause();
            var c = Robolectric.buildActivity(kind, i);
            Open before = open.peek();
            open.push(new Open(c, asked, i));
            c.setup();
            if (before != null) before.c.stop();
        }

        /** What a phone asks the person about before an app may do it. Everything else in the manifest it allows by itself. */
        static final Set<String> ASKED = Set.of("POST_NOTIFICATIONS", "CAMERA", "RECORD_AUDIO", "ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION", "ACCESS_BACKGROUND_LOCATION",
            "READ_CONTACTS", "WRITE_CONTACTS", "GET_ACCOUNTS", "READ_CALENDAR", "WRITE_CALENDAR", "ACTIVITY_RECOGNITION", "BODY_SENSORS", "BODY_SENSORS_BACKGROUND",
            "READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO", "READ_MEDIA_AUDIO", "READ_MEDIA_VISUAL_USER_SELECTED", "ACCESS_MEDIA_LOCATION", "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE",
            "BLUETOOTH_SCAN", "BLUETOOTH_CONNECT", "BLUETOOTH_ADVERTISE", "NEARBY_WIFI_DEVICES", "UWB_RANGING", "READ_PHONE_STATE", "READ_PHONE_NUMBERS", "CALL_PHONE", "ANSWER_PHONE_CALLS",
            "ADD_VOICEMAIL", "USE_SIP", "ACCEPT_HANDOVER", "READ_CALL_LOG", "WRITE_CALL_LOG", "SEND_SMS", "RECEIVE_SMS", "READ_SMS", "RECEIVE_WAP_PUSH", "RECEIVE_MMS");

        static List<String> listed(android.content.Context c) throws Exception {
            String[] p = c.getPackageManager().getPackageInfo(c.getPackageName(), android.content.pm.PackageManager.GET_PERMISSIONS).requestedPermissions;
            return p == null ? List.of() : List.of(p);
        }

        /** What the app may do as it opens: what needs no asking, and after "open again" what was allowed before. */
        static void allowed(Application app) throws Exception {
            List<String> had = List.of(System.getProperty("look.allowed", "").split(" "));
            for (String p : listed(app)) if (had.contains(p) || !ASKED.contains(p.replace("android.permission.", ""))) Shadows.shadowOf(app).grantPermissions(p);
        }

        /** The last question that was answered. */
        Object answered;

        /** Says yes when the app asks for a permission, as a person trying it would. Did it ask? */
        boolean answer(Open o) throws Exception {
            Activity a = o.c.get();
            var ask = Shadows.shadowOf(a).getLastRequestedPermission();
            if (ask == null || ask == answered) return false;
            answered = ask;
            int[] yes = new int[ask.requestedPermissions.length];
            for (int i = 0; i < yes.length; i++) {
                String p = ask.requestedPermissions[i], name = p.replace("android.permission.", "");
                if (listed(a).contains(p)) {
                    Shadows.shadowOf(a.getApplication()).grantPermissions(p);
                    System.setProperty("look.allowed", System.getProperty("look.allowed", "") + " " + p);
                    tell("(it asks for " + name + ", and is allowed)");
                } else {
                    yes[i] = android.content.pm.PackageManager.PERMISSION_DENIED;
                    tell("! it asks for " + name + ", but AndroidManifest.xml doesn't list it, so a phone always says no");
                }
            }
            o.c.pause();
            // The phone takes note that it is answered; without that the next question gets an empty answer.
            org.robolectric.util.ReflectionHelpers.setField(Activity.class, a, "mHasCurrentPermissionsRequest", false);
            a.onRequestPermissionsResult(ask.requestCode, ask.requestedPermissions, yes);
            o.c.resume();
            return true;
        }

        /** Lets the app finish what it began: other screens it opens or closes, and its animations. */
        void settle() throws Exception {
            var app = RuntimeEnvironment.getApplication();
            for (int k = 0; k < 20 && !open.isEmpty(); k++) {
                do ShadowLooper.idleMainLooper(600, TimeUnit.MILLISECONDS); while (busy());
                Activity a = now();
                if (!a.isFinishing() && answer(open.peek())) continue;
                var next = Shadows.shadowOf(a).getNextStartedActivityForResult();
                if (next != null && next.intent.getComponent() == null) {
                    var to = app.getPackageManager().resolveActivity(next.intent, 0);
                    if (to != null && to.activityInfo.packageName.equals(app.getPackageName())) next.intent.setClassName(app, to.activityInfo.name);
                }
                if (next != null && next.intent.getComponent() != null && next.intent.getComponent().getPackageName().equals(app.getPackageName())) start(next.intent, next.requestCode);
                else if (next != null && "android.content.pm.action.REQUEST_PERMISSIONS".equals(next.intent.getAction())) continue; // answered already
                else if (next != null) tell("(it opens something outside the app: " + next.intent.getAction() + ")");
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

        /** Waits a moment, five seconds at most, for what the app does beside its screen. */
        static boolean busy() throws InterruptedException {
            boolean was = false;
            for (int k = 0; k < 250; k++) {
                boolean now = false;
                for (var t : Thread.getAllStackTraces().entrySet())
                    now |= t.getKey() != Thread.currentThread() && (t.getKey().getState() == Thread.State.RUNNABLE || t.getKey().getState() == Thread.State.TIMED_WAITING) && TryMain.where(t.getValue()) != null;
                if (!now) return was;
                was = true;
                Thread.sleep(20);
            }
            return false;
        }

        /** The widget on the home screen, while that is what is looked at. */
        Widgets widgets;
        int widget;

        View widget() {
            View v = widgets.getViewFor(widget);
            float dp = v.getResources().getDisplayMetrics().density;
            v.measure(View.MeasureSpec.makeMeasureSpec((int) (360 * dp), View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec((int) (90 * dp), View.MeasureSpec.EXACTLY));
            v.layout(0, 0, v.getMeasuredWidth(), v.getMeasuredHeight());
            return v;
        }

        /** Leaves the app for the home screen, with its widget on it. */
        void home() throws Exception {
            if (widgets != null) return;
            var app = RuntimeEnvironment.getApplication();
            var all = app.getPackageManager().getPackageInfo(app.getPackageName(), android.content.pm.PackageManager.GET_RECEIVERS | android.content.pm.PackageManager.GET_META_DATA).receivers;
            android.content.pm.ActivityInfo r = null;
            for (var x : all == null ? new android.content.pm.ActivityInfo[0] : all) if (r == null && x.metaData != null && x.metaData.containsKey("android.appwidget.provider")) r = x;
            if (r == null) throw new Stuck("AndroidManifest.xml has no receiver with android.appwidget.provider, so there is no widget");
            int layout = 0;
            try (var x = app.getResources().getXml(r.metaData.getInt("android.appwidget.provider"))) {
                for (int t; (t = x.next()) != org.xmlpull.v1.XmlPullParser.END_DOCUMENT; ) if (t == org.xmlpull.v1.XmlPullParser.START_TAG && x.getName().equals("appwidget-provider")) 
                    layout = x.getAttributeResourceValue("http://schemas.android.com/apk/res/android", "initialLayout", 0);
            }
            if (layout == 0) throw new Stuck("the widget's file in res/xml has no android:initialLayout");
            open.peek().c.pause().stop();
            Shadows.shadowOf(app).clearNextStartedActivities();
            Widgets w = org.robolectric.shadow.api.Shadow.extract(android.appwidget.AppWidgetManager.getInstance(app));
            widget = w.createWidget(Class.forName(r.name).asSubclass(android.appwidget.AppWidgetProvider.class), layout);
            widgets = w;
        }

        void backToApp() {
            if (widgets == null) return;
            widgets = null;
            open.peek().c.restart().start().resume();
        }

        /** What a widget opens when it is pressed. */
        void opened() throws Exception {
            var app = RuntimeEnvironment.getApplication();
            Intent i = widgets == null ? null : Shadows.shadowOf(app).getNextStartedActivity();
            if (i == null || i.getComponent() == null || !i.getComponent().getPackageName().equals(app.getPackageName())) return;
            backToApp();
            start(i, -1);
        }

        void step(String s) throws Exception {
            String[] w = s.strip().split(" ", 2);
            String rest = w.length > 1 ? w[1].strip() : "";
            switch (w[0]) {
                case "press" -> {
                    var m = Pattern.compile("(.*) #(\\d+)").matcher(rest);
                    boolean nths = m.matches();
                    String words = nths ? m.group(1).strip() : rest;
                    int nth = nths ? Math.max(1, Integer.parseInt(m.group(2))) : 1;
                    var seen = seen();
                    var found = seen.stream().filter(x -> x.words.equals(words)).toList();
                    if (found.isEmpty()) found = seen.stream().filter(x -> x.words.equalsIgnoreCase(words)).toList();
                    if (found.size() < nth) throw new Stuck("nothing says \"" + words + "\"" + (nth > 1 ? " " + nth + " times" : "") + ". On the screen: " + said(seen));
                    press(found.get(nth - 1));
                    ShadowLooper.idleMainLooper();
                    opened();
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
                    // "Name" for the one field that says "Pattern name".
                    if (f == null && which.length() > 2) {
                        var part = Pattern.compile("(?i)\\b" + Pattern.quote(which) + "\\b");
                        var near = fields.stream().filter(e -> Stream.of(e.getHint(), e.getContentDescription()).anyMatch(h -> h != null && part.matcher(h).find())).toList();
                        if (near.size() == 1) f = near.get(0);
                    }
                    if (f == null) throw new Stuck("no field \"" + which + "\". The screen has " + fields.size() + " and says: " + said(seen));
                    if (!f.isEnabled()) throw new Stuck("that field can't be written in");
                    f.requestFocus();
                    f.setText(rest.substring(eq + 1).strip());
                    f.setSelection(f.length());
                    filled = f;
                }
                case "home" -> home();
                case "app" -> backToApp();
                case "key" -> {
                    if (widgets != null) { backToApp(); break; }
                    if (rest.equals("Back") || rest.equals("Escape")) {
                        Dialog d = dialog();
                        if (d != null) d.onBackPressed(); else now().onBackPressed();
                    } else if (rest.equals("Enter") && filled != null) filled.onEditorAction(filled.getImeOptions() & android.view.inputmethod.EditorInfo.IME_MASK_ACTION);
                    else throw new Stuck(rest.equals("Enter") ? "no field was filled before it" : "a phone has no key \"" + rest + "\" here: Back or Enter");
                }
                case "wait" -> {
                    var m = Pattern.compile("(?i)(\\d+) *(second|minute|hour|day)s?").matcher(rest);
                    if (!m.matches()) throw new Stuck("write it as: wait 5 minutes (or seconds, hours, days)");
                    long ms = Long.parseLong(m.group(1)) * switch (m.group(2).toLowerCase(Locale.ROOT)) { case "second" -> 1000L; case "minute" -> 60_000L; case "hour" -> 3_600_000L; default -> 86_400_000L; };
                    System.setProperty("look.later", "" + (Long.getLong("look.later", 0L) + ms));
                    // What the app does every second, it does for the last of them.
                    ShadowLooper.idleMainLooper(Math.min(ms, 3000), TimeUnit.MILLISECONDS);
                }
                case "see", "gone" -> {
                    String words = rest.matches("\".*\"") && rest.length() > 2 ? rest.substring(1, rest.length() - 1) : rest;
                    if (words.isBlank()) throw new Stuck("say which words");
                    String on = seen().stream().map(Seen::words).collect(Collectors.joining("\n"));
                    boolean there = flat(w[0].equals("see") ? on + "\n" + String.join("\n", messages()) : on).contains(flat(words));
                    if (there != w[0].equals("see")) throw new Stuck((there ? "it is still there, in \"" + seen().stream().map(Seen::words).filter(x -> flat(x).contains(flat(words))).findFirst().orElse(words) + "\"" : "it isn't there") + ". On the screen: " + said(seen()));
                }
                default -> throw new Stuck("a step starts with press, fill, see, gone, key or wait, or is \"home screen\" or is \"open again\"");
            }
        }

        static String flat(String s) { return s.toLowerCase(Locale.ROOT).replaceAll("[ \\t\u00a0]+", " ").strip(); }

        /** Short messages and notifications, which are not on the screen itself. */
        List<String> messages() {
            List<String> l = new ArrayList<>();
            String toast = org.robolectric.shadows.ShadowToast.getTextOfLatestToast();
            if (toast != null) l.add("(a short message: " + toast + ")");
            for (var n : Shadows.shadowOf(now().getSystemService(android.app.NotificationManager.class)).getAllNotifications()) l.add("(a notification: " + n.extras.getCharSequence("android.title") + ")");
            return l;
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

        View top() { if (widgets != null) return widget(); Dialog d = dialog(); return (d != null ? d.getWindow() : now().getWindow()).getDecorView(); }

        record Seen(View v, String words) {}

        List<Seen> seen() { List<Seen> l = new ArrayList<>(); gather(top(), l, new int[1]); return l; }

        static String said(List<Seen> l) {
            String s = l.stream().map(Seen::words).collect(Collectors.joining(" | "));
            return s.isEmpty() ? "nothing" : System.getProperty("look.how") != null && s.length() > 300 ? s.substring(0, 300) + "\u2026" : s;
        }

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

        void draw(String to) throws Exception {
            if (widgets != null) {
                View v = widget();
                Bitmap b = Bitmap.createBitmap(v.getWidth() + 48, v.getHeight() + 48, Bitmap.Config.ARGB_8888);
                Canvas c = new Canvas(b);
                c.drawColor(0xff2b3a55);
                c.translate(24, 24);
                v.draw(c);
                try (OutputStream o = new FileOutputStream(to)) { b.compress(Bitmap.CompressFormat.PNG, 100, o); }
                return;
            }
            View under = now().getWindow().getDecorView(), top = top();
            Bitmap b = Bitmap.createBitmap(Math.max(1, under.getWidth()), Math.max(1, under.getHeight()), Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            c.drawColor(under.getResources().getConfiguration().isNightModeActive() ? 0xff000000 : 0xffffffff);
            under.draw(c);
            if (top != under) { c.drawColor(0x99000000); c.translate((under.getWidth() - top.getWidth()) / 2f, (under.getHeight() - top.getHeight()) / 2f); top.draw(c); }
            try (OutputStream o = new FileOutputStream(to)) { b.compress(Bitmap.CompressFormat.PNG, 100, o); }
        }

        void picture(String to) throws Exception {
            draw(to);
            var seen = seen();
            for (Seen s : seen) tell(s.words);
            for (String m : messages()) tell(m);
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
