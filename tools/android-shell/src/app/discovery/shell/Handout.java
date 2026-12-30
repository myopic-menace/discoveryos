package app.discovery.shell;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.FileNotFoundException;
import java.io.IOException;

/**
 * Hands one file to the one app the person picked: a file to share, or the
 * empty one a camera puts its photo in. Nobody else can ask for anything.
 */
public class Handout extends ContentProvider {
    static Uri uri(Context c, String id) throws IOException {
        return new Uri.Builder().scheme("content").authority(c.getPackageName() + ".files").appendPath(id).appendPath(Kept.about(c, id).optString("name", "file")).build();
    }

    static Uri fresh(Context c, String id) {
        return new Uri.Builder().scheme("content").authority(c.getPackageName() + ".files").appendPath(id).appendPath("photo.jpg").build();
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
        try {
            return ParcelFileDescriptor.open(Kept.file(getContext(), u.getPathSegments().get(0)), ParcelFileDescriptor.parseMode(mode));
        } catch (IOException | IndexOutOfBoundsException e) {
            throw new FileNotFoundException(String.valueOf(u));
        }
    }

    @Override
    public String getType(Uri u) {
        return Kept.type(String.valueOf(u.getLastPathSegment()), null);
    }

    @Override
    public Cursor query(Uri u, String[] want, String where, String[] args, String order) {
        String[] cols = want == null ? new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE} : want;
        MatrixCursor q = new MatrixCursor(cols, 1);
        MatrixCursor.RowBuilder row = q.newRow();
        for (String s : cols) {
            try {
                row.add(s.equals(OpenableColumns.DISPLAY_NAME) ? u.getLastPathSegment() : s.equals(OpenableColumns.SIZE) ? (Object) Kept.file(getContext(), u.getPathSegments().get(0)).length() : null);
            } catch (IOException e) {
                row.add(null);
            }
        }
        return q;
    }

    @Override
    public Uri insert(Uri u, ContentValues v) {
        return null;
    }

    @Override
    public int delete(Uri u, String where, String[] args) {
        return 0;
    }

    @Override
    public int update(Uri u, ContentValues v, String where, String[] args) {
        return 0;
    }
}
