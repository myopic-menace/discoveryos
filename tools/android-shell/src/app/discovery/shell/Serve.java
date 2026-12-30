package app.discovery.shell;

import android.content.ContentUris;
import android.content.Context;
import android.content.res.AssetFileDescriptor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Matrix;
import android.media.ExifInterface;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.os.Build;
import android.provider.MediaStore;
import android.util.Size;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/** Everything at https://app.local/: the page, the files it keeps, the phone's songs, the icons of its apps. */
final class Serve {
    private Serve() {
    }

    static WebResourceResponse answer(Context c, String key, WebResourceRequest r) {
        Uri u = r.getUrl();
        try {
            List<String> p = u.getPathSegments();
            String first = p.isEmpty() ? "index.html" : p.get(0);
            switch (first) {
                case "index.html": {
                    ByteArrayOutputStream o = new ByteArrayOutputStream();
                    try (InputStream in = c.getAssets().open("index.html")) {
                        Kept.copy(in, o);
                    }
                    String page = new String(o.toByteArray(), StandardCharsets.UTF_8).replace("__PHONE_KEY__", key);
                    return give("text/html", new ByteArrayInputStream(page.getBytes(StandardCharsets.UTF_8)), new HashMap<>());
                }
                case "kept":
                    return kept(c, u, p, range(r));
                case "song":
                    return song(c, Long.parseLong(p.get(1)), range(r));
                case "cover":
                    return picture(cover(c, Long.parseLong(p.get(1))));
                case "app":
                    return picture(Apps.icon(c, p.get(1)));
                default: {
                    String type = Kept.type(u.getLastPathSegment(), null);
                    return give(type, c.getAssets().open(u.getPath().substring(1)), new HashMap<>());
                }
            }
        } catch (IOException | RuntimeException | OutOfMemoryError e) {
            WebResourceResponse no = new WebResourceResponse("text/plain", "utf-8", new ByteArrayInputStream(new byte[0]));
            no.setStatusCodeAndReasonPhrase(404, "Not here");
            return no;
        }
    }

    private static WebResourceResponse give(String type, InputStream in, Map<String, String> head) {
        return new WebResourceResponse(type, "utf-8", 200, "OK", head, in);
    }

    /** Something from outside the app: shown and read, but never run as part of the page. */
    private static Map<String, String> careful() {
        Map<String, String> h = new HashMap<>();
        h.put("Content-Security-Policy", "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:");
        h.put("X-Content-Type-Options", "nosniff");
        return h;
    }

    private static WebResourceResponse kept(Context c, Uri u, List<String> p, long[] range) throws IOException {
        String id = p.get(1);
        File f = Kept.file(c, id);
        if (p.size() > 3 && p.get(2).equals("in")) {
            String path = String.join("/", p.subList(3, p.size()));
            ZipFile z = new ZipFile(f);
            ZipEntry e = z.getEntry(path);
            if (e == null) {
                // Some books write their own names in another case.
                java.util.Enumeration<? extends ZipEntry> all = z.entries();
                while (e == null && all.hasMoreElements()) {
                    ZipEntry x = all.nextElement();
                    e = x.getName().equalsIgnoreCase(path) ? x : null;
                }
            }
            if (e == null) {
                z.close();
                throw new IOException("not in the book");
            }
            InputStream in = new java.io.FilterInputStream(z.getInputStream(e)) {
                @Override
                public void close() throws IOException {
                    super.close();
                    z.close();
                }
            };
            return give(Kept.type(path, null), in, careful());
        }
        int w = 0;
        try {
            w = Math.max(16, Math.min(4000, Integer.parseInt(String.valueOf(u.getQueryParameter("w")))));
        } catch (NumberFormatException e) {
            // The file as it is.
        }
        if (u.getQueryParameter("page") != null) {
            return picture(Books.page(c, id, Integer.parseInt(u.getQueryParameter("page")), w == 0 ? 1080 : w));
        }
        if ("cover".equals(u.getQuery())) {
            return picture(art(f.getPath(), null, null));
        }
        String type = Kept.about(c, id).optString("type");
        if (w > 0 && type.startsWith("image/") && !type.contains("svg")) {
            return picture(small(c, f, id, w));
        }
        return part(type, new FileInputStream(f), 0, f.length(), range);
    }

    private static WebResourceResponse song(Context c, long id, long[] range) throws IOException {
        Uri u = ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, id);
        AssetFileDescriptor d = c.getContentResolver().openAssetFileDescriptor(u, "r");
        if (d == null) {
            throw new IOException("no such song");
        }
        String type = c.getContentResolver().getType(u);
        return part(type == null ? "audio/mpeg" : type, d.createInputStream(), 0, d.getLength(), range);
    }

    // ---------------------------------------------------------------- pieces of long files

    /** "bytes=100-" as {100, -1}; null when the whole file is wanted. */
    private static long[] range(WebResourceRequest r) {
        for (Map.Entry<String, String> h : r.getRequestHeaders().entrySet()) {
            if (h.getKey().equalsIgnoreCase("range") && h.getValue().matches("bytes=\\d+-\\d*")) {
                String[] p = h.getValue().substring(6).split("-");
                return new long[] {Long.parseLong(p[0]), p.length > 1 ? Long.parseLong(p[1]) : -1};
            }
        }
        return null;
    }

    private static WebResourceResponse part(String type, InputStream in, long from, long size, long[] range) throws IOException {
        Map<String, String> h = careful();
        h.put("Accept-Ranges", "bytes");
        if (range == null || size <= 0 || range[0] >= size) {
            if (size > 0) {
                h.put("Content-Length", String.valueOf(size));
            }
            return new WebResourceResponse(type, null, 200, "OK", h, in);
        }
        long end = range[1] < 0 || range[1] >= size ? size - 1 : range[1];
        h.put("Content-Range", "bytes " + range[0] + "-" + end + "/" + size);
        h.put("Content-Length", String.valueOf(end - range[0] + 1));
        return new WebResourceResponse(type, null, 206, "Partial Content", h, new Piece(in, range[0], size));
    }

    /**
     * A file read from the middle. Some versions of the phone's browser skip to
     * the place by themselves, some expect to be there already: the first skip
     * or the first read tells which.
     */
    private static final class Piece extends InputStream {
        private final InputStream in;
        private final long from, size;
        private boolean there;

        Piece(InputStream in, long from, long size) {
            this.in = in;
            this.from = from;
            this.size = size;
        }

        private void go() throws IOException {
            if (!there) {
                there = true;
                skipAll(from);
            }
        }

        private long skipAll(long n) throws IOException {
            long left = n;
            while (left > 0) {
                long s = in.skip(left);
                if (s <= 0) {
                    break;
                }
                left -= s;
            }
            return n - left;
        }

        @Override
        public int read() throws IOException {
            go();
            return in.read();
        }

        @Override
        public int read(byte[] b, int at, int n) throws IOException {
            go();
            return in.read(b, at, n);
        }

        @Override
        public long skip(long n) throws IOException {
            there = true;
            return skipAll(n);
        }

        @Override
        public int available() throws IOException {
            return there ? in.available() : (int) Math.min(Integer.MAX_VALUE, size);
        }

        @Override
        public void close() throws IOException {
            in.close();
        }
    }

    // ---------------------------------------------------------------- pictures

    static WebResourceResponse picture(Bitmap b) throws IOException {
        if (b == null) {
            throw new IOException("no picture");
        }
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        boolean clear = b.hasAlpha();
        b.compress(clear ? Bitmap.CompressFormat.PNG : Bitmap.CompressFormat.JPEG, 88, o);
        Map<String, String> h = careful();
        h.put("Cache-Control", "max-age=3600");
        return give(clear ? "image/png" : "image/jpeg", new ByteArrayInputStream(o.toByteArray()), h);
    }

    private static File cache(Context c) {
        File d = new File(c.getCacheDir(), "small");
        d.mkdirs();
        return d;
    }

    static void forget(Context c, String id) {
        File[] all = cache(c).listFiles((d, n) -> n.startsWith(id));
        for (File f : all == null ? new File[0] : all) {
            f.delete();
        }
    }

    /** A photo as wide as asked and the right way up; kept, as big ones take a while. */
    private static Bitmap small(Context c, File f, String id, int w) throws IOException {
        File kept = new File(cache(c), id + "-" + w);
        Bitmap b = kept.exists() ? BitmapFactory.decodeFile(kept.getPath()) : null;
        if (b != null) {
            return b;
        }
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(f.getPath(), o);
        int turn = 0;
        try {
            int way = new ExifInterface(f.getPath()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1);
            turn = way == ExifInterface.ORIENTATION_ROTATE_90 ? 90 : way == ExifInterface.ORIENTATION_ROTATE_180 ? 180 : way == ExifInterface.ORIENTATION_ROTATE_270 ? 270 : 0;
        } catch (IOException e) {
            // It doesn't say, so it's upright.
        }
        int across = turn % 180 == 0 ? o.outWidth : o.outHeight;
        o.inJustDecodeBounds = false;
        o.inSampleSize = 1;
        while (across / (o.inSampleSize * 2) >= w) {
            o.inSampleSize *= 2;
        }
        b = BitmapFactory.decodeFile(f.getPath(), o);
        if (b == null) {
            throw new IOException("not a picture");
        }
        float s = Math.min(1f, (float) w / (turn % 180 == 0 ? b.getWidth() : b.getHeight()));
        if (s < 1f || turn != 0) {
            Matrix m = new Matrix();
            m.postScale(s, s);
            m.postRotate(turn);
            b = Bitmap.createBitmap(b, 0, 0, b.getWidth(), b.getHeight(), m, true);
        }
        File t = File.createTempFile("new", null, cache(c));
        try (OutputStream out = new FileOutputStream(t)) {
            b.compress(b.hasAlpha() ? Bitmap.CompressFormat.PNG : Bitmap.CompressFormat.JPEG, 88, out);
        }
        t.renameTo(kept);
        return b;
    }

    /** The picture inside a song. */
    static Bitmap art(String path, Context c, Uri u) throws IOException {
        MediaMetadataRetriever m = new MediaMetadataRetriever();
        try {
            if (path != null) {
                m.setDataSource(path);
            } else {
                m.setDataSource(c, u);
            }
            byte[] b = m.getEmbeddedPicture();
            if (b == null) {
                return null;
            }
            BitmapFactory.Options o = new BitmapFactory.Options();
            o.inJustDecodeBounds = true;
            BitmapFactory.decodeByteArray(b, 0, b.length, o);
            o.inJustDecodeBounds = false;
            o.inSampleSize = Math.max(1, Integer.highestOneBit(Math.max(1, o.outWidth / 500)));
            return BitmapFactory.decodeByteArray(b, 0, b.length, o);
        } finally {
            m.release();
        }
    }

    private static Bitmap cover(Context c, long id) throws IOException {
        Uri u = ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, id);
        return Build.VERSION.SDK_INT >= 29 ? c.getContentResolver().loadThumbnail(u, new Size(500, 500), null) : art(null, c, u);
    }

    /** The picture at one of the app's own addresses, for the music's notification. */
    static Bitmap at(Context c, String url) {
        try {
            Uri u = Uri.parse(url);
            List<String> p = u.getPathSegments();
            if (!Page.HOST.equals(u.getHost()) || p.size() < 2) {
                return url.startsWith("data:image/") ? data(url) : null;
            }
            if (p.get(0).equals("cover")) {
                return cover(c, Long.parseLong(p.get(1)));
            }
            File f = Kept.file(c, p.get(1));
            return "cover".equals(u.getQuery()) ? art(f.getPath(), null, null) : small(c, f, p.get(1), 480);
        } catch (IOException | RuntimeException | OutOfMemoryError e) {
            return null;
        }
    }

    static Bitmap data(String url) {
        try {
            byte[] b = android.util.Base64.decode(url.substring(url.indexOf(',') + 1), android.util.Base64.DEFAULT);
            return BitmapFactory.decodeByteArray(b, 0, b.length);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }
}
