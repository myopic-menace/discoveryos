package app.discovery.shell;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.provider.MediaStore;
import android.util.Base64;
import android.view.WindowManager;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** What the page asks of the phone (phone.js), one word at a time. */
final class Calls {
    static final String REFUSED = "The person didn't allow it. It can be turned on in the phone's settings for this app.";
    private static final ExecutorService WORK = Executors.newSingleThreadExecutor();

    interface Job {
        Object run() throws Exception;
    }

    private Calls() {
    }

    static String json(Object o) {
        if (o == null || o == JSONObject.NULL) {
            return "null";
        }
        return o instanceof String ? JSONObject.quote((String) o) : o.toString();
    }

    private static String why(Exception e) {
        if (e instanceof Said) {
            return e.getMessage();
        }
        if (e instanceof IOException) {
            return "The file could not be read or kept" + (new File("/data").getUsableSpace() < 50_000_000 ? ": the phone is nearly full." : ".");
        }
        return "That didn't work on this phone (" + e.getClass().getSimpleName() + ").";
    }

    /** Something to tell the page in plain words. */
    static class Said extends Exception {
        private static final long serialVersionUID = 1;

        Said(String s) {
            super(s);
        }
    }

    /** Away from the screen, so the page never stands still. */
    static void work(Page p, int id, Job j) {
        WORK.execute(() -> {
            try {
                p.answer(id, true, j.run());
            } catch (Exception e) {
                p.answer(id, false, why(e));
            } catch (OutOfMemoryError e) {
                p.answer(id, false, "That is too big for this phone.");
            }
        });
    }

    /** With permissions, asked for now if need be. With the app closed nobody can be asked. */
    private static void with(Page p, int id, List<String> names, Runnable then) {
        if (p.on != null) {
            p.on.permit(names, ok -> {
                if (ok) {
                    then.run();
                } else {
                    p.answer(id, false, REFUSED);
                }
            });
        } else if (p.c.checkSelfPermission(names.get(0)) == android.content.pm.PackageManager.PERMISSION_GRANTED) {
            then.run();
        } else {
            p.answer(id, false, REFUSED);
        }
    }

    static void run(Page p, int id, String name, JSONArray a) {
        try {
            go(p, id, name, a);
        } catch (ActivityNotFoundException e) {
            p.answer(id, false, "No app on this phone can do that.");
        } catch (Exception e) {
            p.answer(id, false, why(e));
        }
    }

    private static void go(Page p, int id, String name, JSONArray a) throws Exception {
        Context c = p.c;
        Main on = p.on;
        switch (name) {
            case "remind": {
                double at = a.optDouble(3, 0);
                // Too small to be a date: meant as "this long from now".
                long when = at < 100_000_000_000L ? System.currentTimeMillis() + (long) at : (long) at;
                if (on != null && Build.VERSION.SDK_INT >= 33) {
                    on.permit(List.of(Manifest.permission.POST_NOTIFICATIONS), ok -> { });
                }
                Reminders.set(c, a.optString(0), a.optString(1), a.optString(2), when, a.optBoolean(4));
                break;
            }
            case "cancelReminder":
                Reminders.cancel(c, a.optString(0));
                break;
            case "vibrate": {
                Vibrator v = c.getSystemService(Vibrator.class);
                if (v != null && v.hasVibrator()) {
                    v.vibrate(VibrationEffect.createOneShot(Math.max(1, Math.min(a.optInt(0), 2000)), VibrationEffect.DEFAULT_AMPLITUDE));
                }
                break;
            }
            case "pressed":
                p.pressed();
                break;
            case "widget":
                Widget.fill(c, a.getJSONObject(0));
                break;
            case "files":
                work(p, id, () -> Kept.all(c));
                break;
            case "forget":
                work(p, id, () -> Kept.forget(c, a.optString(0)));
                break;
            case "keepStart":
                work(p, id, () -> Kept.start(c, a.optString(0), a.optString(1), a.optBoolean(2)));
                break;
            case "keepPart":
                work(p, id, () -> {
                    Kept.part(c, a.optString(0), Base64.decode(a.optString(1), Base64.DEFAULT));
                    return null;
                });
                break;
            case "keepEnd":
                work(p, id, () -> Kept.end(c, a.optString(0)));
                break;
            case "pdf":
                work(p, id, () -> Books.about(c, a.optString(0)));
                break;
            case "pdfText":
                work(p, id, () -> Books.text(c, a.optString(0), a.optInt(1)));
                break;
            case "songs":
                with(p, id, List.of(Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_AUDIO : Manifest.permission.READ_EXTERNAL_STORAGE), () -> work(p, id, () -> Songs.all(c)));
                break;
            case "musicPlay":
                Music.play(c, a.getJSONArray(0), a.optInt(1), a.optJSONObject(2) == null ? new JSONObject() : a.getJSONObject(2));
                p.answer(id, true, true);
                break;
            case "music":
                p.answer(id, true, Music.call(c, a.optString(0), a.optDouble(1, 0)));
                break;
            case "steps":
                if (Build.VERSION.SDK_INT >= 34 && Health.here(c)) {
                    with(p, id, Health.permissions("steps"), () -> Health.steps(p, id));
                } else if (Build.VERSION.SDK_INT >= 29) {
                    with(p, id, List.of(Manifest.permission.ACTIVITY_RECOGNITION), () -> Steps.read(p, id));
                } else {
                    Steps.read(p, id);
                }
                break;
            case "health":
                if (Health.permissions(a.optString(0)).isEmpty()) {
                    throw new Said("health knows steps, sleep, weight and heart.");
                }
                if (Build.VERSION.SDK_INT < 34 || !Health.here(c)) {
                    throw new Said("Health Connect needs Android 14 or newer.");
                }
                with(p, id, Health.permissions(a.optString(0)), () -> Health.read(p, id, a.optString(0), a.optInt(1, 30)));
                break;
            case "apps":
                Apps.watch(on);
                work(p, id, () -> Apps.all(c));
                break;
            case "isHome":
                p.answer(id, true, Apps.isHome(c));
                break;
            default:
                if (on == null) {
                    throw new Said("That needs the app to be open.");
                }
                seen(p, on, id, name, a);
        }
    }

    /** What needs the app on the screen. */
    private static void seen(Page p, Main on, int id, String name, JSONArray a) throws Exception {
        switch (name) {
            case "share":
                on.open(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, a.optString(0)), null));
                break;
            case "shareFile": {
                Uri u = Handout.uri(on, a.optString(0));
                Intent i = new Intent(Intent.ACTION_SEND).setType(on.getContentResolver().getType(u)).putExtra(Intent.EXTRA_STREAM, u).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                i.setClipData(android.content.ClipData.newRawUri(null, u));
                on.open(Intent.createChooser(i, null));
                break;
            }
            case "keepScreenOn":
                if (a.optBoolean(0)) {
                    on.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                } else {
                    on.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                }
                break;
            case "save": {
                JSONObject f = Kept.about(on, a.optString(1));
                String title = a.optString(0).isEmpty() ? f.optString("name", "file") : a.optString(0);
                save(p, on, id, title, Kept.type(title, f.optString("type")), Kept.file(on, a.optString(1)));
                break;
            }
            case "pick":
                pick(p, on, id, a.optString(0), a.optBoolean(1));
                break;
            case "photo":
                // Asked for only if the page also uses the camera itself: then Android wants it here too.
                if (on.declares(Manifest.permission.CAMERA)) {
                    on.permit(List.of(Manifest.permission.CAMERA), ok -> {
                        if (ok) {
                            photo(p, on, id);
                        } else {
                            p.answer(id, false, REFUSED);
                        }
                    });
                } else {
                    photo(p, on, id);
                }
                break;
            case "addWidget":
                p.answer(id, true, Widget.add(on));
                break;
            case "openApp":
                p.answer(id, true, Apps.open(on, a.optString(0)));
                break;
            case "appInfo":
                on.open(new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", a.optString(0).split("/")[0], null)));
                p.answer(id, true, true);
                break;
            case "becomeHome":
                on.becomeHome(() -> p.answer(id, true, Apps.isHome(on)));
                break;
            case "backup": {
                File z = new File(on.getCacheDir(), "backup.zip");
                String kept = a.optString(0, "{}");
                work(p, 0, () -> {
                    try {
                        Backup.write(on, kept, z);
                        String day = new java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US).format(new java.util.Date());
                        String app = on.getApplicationInfo().loadLabel(on.getPackageManager()).toString();
                        Page.UI.post(() -> save(p, on, id, app + " backup " + day + ".zip", "application/zip", z));
                    } catch (IOException | JSONException e) {
                        p.answer(id, false, why(e));
                    }
                    return null;
                });
                break;
            }
            case "restore":
                on.ask(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), (r, d) -> {
                    if (r != Activity.RESULT_OK || d == null || d.getData() == null) {
                        p.answer(id, true, null);
                    } else {
                        work(p, id, () -> Backup.read(on, d.getData()));
                    }
                });
                break;
            default:
                throw new Said("The phone has nothing called " + name + ".");
        }
    }

    /** Ask where a file goes, and put it there. */
    private static void save(Page p, Main on, int id, String name, String type, File from) {
        Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type).putExtra(Intent.EXTRA_TITLE, name);
        try {
            on.ask(i, (r, d) -> {
                if (r != Activity.RESULT_OK || d == null || d.getData() == null) {
                    p.answer(id, true, false);
                    return;
                }
                work(p, id, () -> {
                    try (InputStream in = new FileInputStream(from); OutputStream o = on.getContentResolver().openOutputStream(d.getData(), "wt")) {
                        Kept.copy(in, o);
                    } catch (IOException | RuntimeException e) {
                        Page.UI.post(() -> on.say("It couldn't be saved."));
                        throw e;
                    }
                    Page.UI.post(() -> on.say("Saved"));
                    return true;
                });
            });
        } catch (ActivityNotFoundException e) {
            p.answer(id, false, "No app on this phone can do that.");
        }
    }

    private static void pick(Page p, Main on, int id, String kind, boolean many) {
        Intent i;
        if ((kind.equals("photo") || kind.equals("video")) && Build.VERSION.SDK_INT >= 33) {
            i = new Intent(MediaStore.ACTION_PICK_IMAGES).setType(kind.equals("photo") ? "image/*" : "video/*");
            if (many) {
                i.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, Math.min(100, MediaStore.getPickImagesMaxLimit()));
            }
        } else {
            i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many);
            switch (kind) {
                case "photo":
                    i.setType("image/*");
                    break;
                case "audio":
                    i.setType("audio/*");
                    break;
                case "video":
                    i.setType("video/*");
                    break;
                case "book":
                    i.setType("*/*").putExtra(Intent.EXTRA_MIME_TYPES, new String[] {"application/epub+zip", "application/pdf", "text/*"});
                    break;
                default:
                    i.setType(kind.contains("/") ? kind : "*/*");
            }
        }
        on.ask(i, (r, d) -> {
            List<Uri> got = new ArrayList<>();
            if (r == Activity.RESULT_OK && d != null) {
                if (d.getClipData() != null) {
                    for (int k = 0; k < d.getClipData().getItemCount(); k++) {
                        got.add(d.getClipData().getItemAt(k).getUri());
                    }
                } else if (d.getData() != null) {
                    got.add(d.getData());
                }
            }
            work(p, id, () -> {
                JSONArray all = new JSONArray();
                for (Uri u : got) {
                    all.put(Kept.take(on, u));
                }
                return all;
            });
        });
    }

    private static void photo(Page p, Main on, int id) {
        String f = Kept.name();
        Uri to = Handout.fresh(on, f);
        Intent i = new Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, to).addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_READ_URI_PERMISSION);
        i.setClipData(android.content.ClipData.newRawUri(null, to));
        try {
            on.ask(i, (r, d) -> work(p, id, () -> Kept.shot(on, f, r == Activity.RESULT_OK)));
        } catch (ActivityNotFoundException | SecurityException e) {
            p.answer(id, false, "No camera app was found on this phone.");
        }
    }
}
