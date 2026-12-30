package forge.app;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

// <part>
/** Lets another app (the camera, a mail) read or write one file of the folder "shared", and nothing else. */
public class Files extends ContentProvider {
    static File folder(Context c) { File f = new File(c.getFilesDir(), "shared"); f.mkdirs(); return f; }

    static Uri uri(Context c, File f) { return new Uri.Builder().scheme("content").authority(c.getPackageName() + ".files").appendPath(f.getName()).build(); }

    private File file(Uri u) throws FileNotFoundException {
        try {
            File f = new File(folder(getContext()), String.valueOf(u.getLastPathSegment())).getCanonicalFile();
            if (folder(getContext()).getCanonicalFile().equals(f.getParentFile())) return f;
        } catch (IOException e) { /* below */ }
        throw new FileNotFoundException("not shared: " + u);
    }

    @Override public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException { return ParcelFileDescriptor.open(file(u), ParcelFileDescriptor.parseMode(mode)); }

    @Override public Cursor query(Uri u, String[] columns, String where, String[] args, String order) {
        MatrixCursor c = new MatrixCursor(new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
        try { File f = file(u); c.addRow(new Object[] {f.getName(), f.length()}); } catch (FileNotFoundException e) { /* an empty answer */ }
        return c;
    }

    @Override public String getType(Uri u) {
        String type = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(android.webkit.MimeTypeMap.getFileExtensionFromUrl(u.toString()));
        return type == null ? "application/octet-stream" : type;
    }

    @Override public boolean onCreate() { return true; }
    @Override public Uri insert(Uri u, ContentValues v) { return null; }
    @Override public int update(Uri u, ContentValues v, String w, String[] a) { return 0; }
    @Override public int delete(Uri u, String w, String[] a) { return 0; }
}
// </part>
