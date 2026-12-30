package forge.app;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;
import java.util.ArrayList;
import java.util.List;

/** Everything the app keeps, in one database on the phone. */
final class Store extends SQLiteOpenHelper {
    Store(Context c) {
        super(c, "app.db", null, 1);
    }

    @Override public void onCreate(SQLiteDatabase db) {
        db.execSQL("CREATE TABLE notes (id INTEGER PRIMARY KEY, title TEXT NOT NULL, text TEXT NOT NULL, changed INTEGER NOT NULL)");
    }

    /** To add a table or column later: raise the 1 above and add it here, so nothing saved is lost. */
    @Override public void onUpgrade(SQLiteDatabase db, int from, int to) {}

    List<Note> all() {
        List<Note> found = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery("SELECT id, title, text, changed FROM notes ORDER BY changed DESC", null)) {
            while (c.moveToNext()) found.add(new Note(c.getLong(0), c.getString(1), c.getString(2), c.getLong(3)));
        }
        return found;
    }

    Note get(long id) {
        for (Note n : all()) if (n.id() == id) return n;
        return null;
    }

    /** Saves a new note (id 0) or changes the one with this id. */
    void save(long id, String title, String text) {
        ContentValues v = new ContentValues();
        v.put("title", title);
        v.put("text", text);
        v.put("changed", System.currentTimeMillis());
        if (id == 0) getWritableDatabase().insertOrThrow("notes", null, v);
        else getWritableDatabase().update("notes", v, "id = ?", new String[] {String.valueOf(id)});
    }

    void delete(long id) {
        getWritableDatabase().delete("notes", "id = ?", new String[] {String.valueOf(id)});
    }
}
