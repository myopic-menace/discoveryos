package app.discovery.shell;

import android.content.Context;
import android.database.Cursor;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

/**
 * Files the app keeps: photos, books, music, whatever the page was given or
 * made. Each is a file of its own beside a small note about it, so a book of
 * 300 MB is no trouble. The page reads them at https://app.local/kept/ID.
 */
final class Kept {
    private Kept() {
    }

    static File dir(Context c) {
        File d = new File(c.getFilesDir(), "kept");
        d.mkdirs();
        return d;
    }

    /** Files only on their way somewhere: to be saved or shared, then forgotten. */
    private static File passing(Context c) {
        File d = new File(c.getCacheDir(), "passing");
        d.mkdirs();
        return d;
    }

    static String name() {
        return "k" + UUID.randomUUID().toString().replace("-", "").substring(0, 16);
    }

    static File file(Context c, String id) throws IOException {
        if (id == null || !id.matches("[kt][0-9a-f]{16}")) {
            throw new IOException("no such file");
        }
        return new File(id.startsWith("t") ? passing(c) : dir(c), id);
    }

    private static File note(Context c, String id) throws IOException {
        return new File(file(c, id).getPath() + ".json");
    }

    static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] b = new byte[1 << 16];
        for (int n; (n = in.read(b)) > 0; ) {
            out.write(b, 0, n);
        }
    }

    static String read(File f) throws IOException {
        try (InputStream in = new FileInputStream(f)) {
            java.io.ByteArrayOutputStream o = new java.io.ByteArrayOutputStream();
            copy(in, o);
            return new String(o.toByteArray(), StandardCharsets.UTF_8);
        }
    }

    /** Whole or not at all, also if the battery dies in the middle. */
    static void write(File f, String text) throws IOException {
        File t = new File(f.getPath() + ".new");
        try (FileOutputStream o = new FileOutputStream(t)) {
            o.write(text.getBytes(StandardCharsets.UTF_8));
            o.getFD().sync();
        }
        if (!t.renameTo(f)) {
            throw new IOException("not kept");
        }
    }

    static String type(String name, String said) {
        String ext = name.contains(".") ? name.substring(name.lastIndexOf('.') + 1).toLowerCase(java.util.Locale.ROOT) : "";
        if (ext.equals("epub")) {
            return "application/epub+zip";
        }
        String t = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
        boolean vague = said == null || !said.contains("/") || said.endsWith("*") || said.equals("application/octet-stream") || said.equals("text/plain");
        return !vague ? said.split(";")[0] : t != null ? t : said != null && said.equals("text/plain") ? said : "application/octet-stream";
    }

    /** What the page is told about a file. */
    static JSONObject about(Context c, String id) throws IOException {
        try {
            JSONObject o = new JSONObject(read(note(c, id)));
            String url = "https://" + Page.HOST + "/kept/" + id, t = o.optString("type");
            o.put("id", id).put("url", url).put("size", file(c, id).length());
            o.put("small", t.startsWith("image/") ? url + "?w=480" : t.equals("application/pdf") ? url + "?page=0&w=480" : "");
            if (t.startsWith("audio/")) {
                o.put("cover", o.optBoolean("art") ? url + "?cover" : "");
            }
            o.remove("art");
            return o;
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    static JSONArray all(Context c) {
        List<JSONObject> l = new ArrayList<>();
        String[] names = dir(c).list();
        for (String n : names == null ? new String[0] : names) {
            if (n.endsWith(".json")) {
                try {
                    l.add(about(c, n.substring(0, n.length() - 5)));
                } catch (IOException e) {
                    // A note without its file is passed over.
                }
            }
        }
        l.sort((a, b) -> Long.compare(b.optLong("added"), a.optLong("added")));
        return new JSONArray(l);
    }

    static boolean forget(Context c, String id) throws IOException {
        boolean had = note(c, id).delete();
        Serve.forget(c, id);
        return file(c, id).delete() | had;
    }

    /** The file is there; now it gets its note. */
    private static JSONObject settle(Context c, String id, String name, String type) throws IOException {
        try {
            String t = type(name, type);
            JSONObject o = new JSONObject().put("name", name).put("type", t).put("added", System.currentTimeMillis());
            if (t.startsWith("audio/")) {
                song(file(c, id), o);
            }
            write(note(c, id), o.toString());
            return about(c, id);
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    private static void song(File f, JSONObject o) throws JSONException {
        MediaMetadataRetriever m = new MediaMetadataRetriever();
        try {
            m.setDataSource(f.getPath());
            String t = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE);
            String name = o.optString("name");
            o.put("title", t != null && !t.trim().isEmpty() ? t : name.replaceAll("\\.[A-Za-z0-9]{2,4}$", ""));
            o.put("artist", or(m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)));
            o.put("album", or(m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)));
            String ms = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION);
            o.put("seconds", ms == null ? 0 : Long.parseLong(ms) / 1000.0);
            o.put("art", m.getEmbeddedPicture() != null);
        } catch (RuntimeException e) {
            // Not a song Android can read: it is kept all the same.
            if (!o.has("title")) {
                o.put("title", o.optString("name")).put("artist", "").put("album", "").put("seconds", 0);
            }
        } finally {
            try {
                m.release();
            } catch (IOException | RuntimeException e) {
                // Nothing left to close.
            }
        }
    }

    private static String or(String s) {
        return s == null ? "" : s;
    }

    /** Take in something the person picked. */
    static JSONObject take(Context c, Uri from) throws IOException {
        String name = null;
        try (Cursor q = c.getContentResolver().query(from, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (q != null && q.moveToFirst()) {
                name = q.getString(0);
            }
        } catch (RuntimeException e) {
            // It has no name to give.
        }
        String id = name(), type = c.getContentResolver().getType(from);
        try (InputStream in = c.getContentResolver().openInputStream(from); OutputStream out = new FileOutputStream(file(c, id))) {
            if (in == null) {
                throw new IOException("nothing there");
            }
            copy(in, out);
        } catch (IOException | RuntimeException e) {
            file(c, id).delete();
            throw e instanceof IOException ? (IOException) e : new IOException(e);
        }
        return settle(c, id, name == null || name.isEmpty() ? "file" : name, type);
    }

    /** What the camera left, or null if no picture was taken. */
    static JSONObject shot(Context c, String id, boolean taken) throws IOException {
        File f = file(c, id);
        if (!taken || f.length() == 0) {
            f.delete();
            return null;
        }
        String day = new java.text.SimpleDateFormat("yyyy-MM-dd HH.mm.ss", java.util.Locale.US).format(new java.util.Date());
        return settle(c, id, "Photo " + day + ".jpg", "image/jpeg");
    }

    // ---------------------------------------------------------------- made by the page, piece by piece

    static String start(Context c, String name, String type, boolean pass) throws IOException {
        String id = pass ? "t" + name().substring(1) : name();
        if (pass) {
            File[] old = passing(c).listFiles();
            for (File f : old == null ? new File[0] : old) {
                if (System.currentTimeMillis() - f.lastModified() > 3_600_000) {
                    f.delete();
                }
            }
        }
        try {
            write(new File(file(c, id).getPath() + ".coming"), new JSONObject().put("name", name).put("type", type).toString());
        } catch (JSONException e) {
            throw new IOException(e);
        }
        new FileOutputStream(file(c, id)).close();
        return id;
    }

    static void part(Context c, String id, byte[] b) throws IOException {
        try (OutputStream o = new FileOutputStream(file(c, id), true)) {
            o.write(b);
        }
    }

    static JSONObject end(Context c, String id) throws IOException {
        File k = new File(file(c, id).getPath() + ".coming");
        try {
            JSONObject o = new JSONObject(read(k));
            k.delete();
            return settle(c, id, o.optString("name", "file"), o.optString("type"));
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }
}
