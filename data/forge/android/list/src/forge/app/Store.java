package forge.app;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;
import java.util.ArrayList;
import java.util.List;

/** Everything the app keeps. */
final class Store extends SQLiteOpenHelper {
    record Recipe(long id, String name, int minutes) {}

    Store(Context c) { super(c, "app.db", null, 1); }

    @Override public void onCreate(SQLiteDatabase db) {
        db.execSQL("CREATE TABLE recipe (id INTEGER PRIMARY KEY, name TEXT NOT NULL, minutes INTEGER NOT NULL)");
    }

    @Override public void onUpgrade(SQLiteDatabase db, int from, int to) {}

    // <part>
    /** Names with these words in them, by name or the quickest first. */
    List<Recipe> find(String words, boolean quickest) {
        List<Recipe> l = new ArrayList<>();
        String like = "%" + words.strip().replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%";
        String order = quickest ? "minutes, name COLLATE LOCALIZED" : "name COLLATE LOCALIZED";
        try (Cursor c = getReadableDatabase().rawQuery("SELECT id, name, minutes FROM recipe WHERE name LIKE ? ESCAPE '\\' ORDER BY " + order, new String[] {like})) {
            while (c.moveToNext()) l.add(new Recipe(c.getLong(0), c.getString(1), c.getInt(2)));
        }
        return l;
    }

    /** id 0 is a new one. With its old id a deleted one comes back as it was. */
    void put(Recipe r) {
        ContentValues v = new ContentValues();
        if (r.id() != 0) v.put("id", r.id());
        v.put("name", r.name());
        v.put("minutes", r.minutes());
        getWritableDatabase().insertWithOnConflict("recipe", null, v, SQLiteDatabase.CONFLICT_REPLACE);
    }

    void drop(long id) { getWritableDatabase().delete("recipe", "id = ?", new String[] {"" + id}); }
    // </part>
}
