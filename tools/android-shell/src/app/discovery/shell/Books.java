package app.discovery.shell;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.pdf.PdfRenderer;
import android.os.Build;
import android.os.ParcelFileDescriptor;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;

/** PDFs, a page at a time. The last one stays open, as pages are turned one after the other. */
final class Books {
    private static PdfRenderer open;
    private static String which = "";

    private Books() {
    }

    private static PdfRenderer get(Context c, String id) throws IOException {
        if (open != null && which.equals(id)) {
            return open;
        }
        if (open != null) {
            open.close();
            open = null;
        }
        try {
            open = new PdfRenderer(ParcelFileDescriptor.open(Kept.file(c, id), ParcelFileDescriptor.MODE_READ_ONLY));
        } catch (SecurityException e) {
            throw new IOException("locked", e);
        }
        which = id;
        return open;
    }

    static synchronized JSONObject about(Context c, String id) throws JSONException, Calls.Said {
        try {
            PdfRenderer r = get(c, id);
            try (PdfRenderer.Page p = r.openPage(0)) {
                return new JSONObject().put("pages", r.getPageCount()).put("width", p.getWidth()).put("height", p.getHeight());
            }
        } catch (IOException e) {
            throw new Calls.Said(e.getCause() instanceof SecurityException ? "This PDF is locked with a password." : "This PDF could not be opened.");
        }
    }

    static synchronized Bitmap page(Context c, String id, int n, int w) throws IOException {
        try (PdfRenderer.Page p = get(c, id).openPage(n)) {
            Bitmap b = Bitmap.createBitmap(w, Math.max(1, Math.min(6000, Math.round((float) w * p.getHeight() / p.getWidth()))), Bitmap.Config.ARGB_8888);
            b.eraseColor(Color.WHITE);
            p.render(b, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
            b.setHasAlpha(false);
            return b;
        }
    }

    /** The words on a page, where the phone can read them (Android 15 on). */
    static synchronized String text(Context c, String id, int n) throws IOException {
        if (Build.VERSION.SDK_INT < 35) {
            return "";
        }
        StringBuilder s = new StringBuilder();
        try (PdfRenderer.Page p = get(c, id).openPage(n)) {
            for (android.graphics.pdf.content.PdfPageTextContent t : p.getTextContents()) {
                s.append(t.getText()).append('\n');
            }
        }
        return s.toString().trim();
    }
}
