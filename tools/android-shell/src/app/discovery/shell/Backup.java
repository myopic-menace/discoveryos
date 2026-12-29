package app.discovery.shell;

import android.content.Context;
import android.net.Uri;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.zip.Deflater;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

/** Everything the app holds, in one file: what the page keeps (as text) and its files. */
final class Backup {
    private Backup() {
    }

    static void write(Context c, String kept, File to) throws IOException, JSONException {
        try (ZipOutputStream z = new ZipOutputStream(new FileOutputStream(to))) {
            z.setLevel(Deflater.BEST_SPEED);
            z.putNextEntry(new ZipEntry("data.json"));
            z.write(new JSONObject().put("app", c.getPackageName()).put("made", System.currentTimeMillis()).put("kept", new JSONObject(kept)).toString().getBytes(StandardCharsets.UTF_8));
            File[] all = Kept.dir(c).listFiles((d, n) -> n.matches("k[0-9a-f]{16}(\\.json)?"));
            for (File f : all == null ? new File[0] : all) {
                z.putNextEntry(new ZipEntry("kept/" + f.getName()));
                try (InputStream in = new FileInputStream(f)) {
                    Kept.copy(in, z);
                }
            }
        }
    }

    /** Put it back: the files here, and the text handed to the page. Nothing is touched until the whole backup was read. */
    static String read(Context c, Uri from) throws IOException, JSONException, Calls.Said {
        File fresh = new File(c.getFilesDir(), "kept.new"), old = new File(c.getFilesDir(), "kept.old");
        wipe(fresh);
        fresh.mkdirs();
        String data = null;
        try (InputStream raw = c.getContentResolver().openInputStream(from); ZipInputStream z = new ZipInputStream(raw)) {
            for (ZipEntry e; (e = z.getNextEntry()) != null; ) {
                if (e.getName().equals("data.json")) {
                    ByteArrayOutputStream o = new ByteArrayOutputStream();
                    Kept.copy(z, o);
                    data = new String(o.toByteArray(), StandardCharsets.UTF_8);
                } else if (e.getName().matches("kept/k[0-9a-f]{16}(\\.json)?")) {
                    try (OutputStream o = new FileOutputStream(new File(fresh, e.getName().substring(5)))) {
                        Kept.copy(z, o);
                    }
                }
            }
        }
        JSONObject d;
        try {
            d = new JSONObject(String.valueOf(data));
            if (!c.getPackageName().equals(d.getString("app"))) {
                throw new JSONException("another app");
            }
        } catch (JSONException e) {
            wipe(fresh);
            throw new Calls.Said("That file isn't a backup of this app.");
        }
        wipe(old);
        File now = Kept.dir(c);
        if (!now.renameTo(old) || !fresh.renameTo(now)) {
            old.renameTo(now);
            throw new IOException("not put back");
        }
        wipe(old);
        return d.getJSONObject("kept").toString();
    }

    private static void wipe(File d) {
        File[] all = d.listFiles();
        for (File f : all == null ? new File[0] : all) {
            f.delete();
        }
        d.delete();
    }
}
