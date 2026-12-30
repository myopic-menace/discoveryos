package app.discovery.shell;

import android.content.Context;
import android.database.Cursor;
import android.provider.MediaStore;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** The music on the phone. */
final class Songs {
    private Songs() {
    }

    static JSONArray all(Context c) throws JSONException {
        JSONArray out = new JSONArray();
        String[] want = {MediaStore.Audio.Media._ID, MediaStore.Audio.Media.TITLE, MediaStore.Audio.Media.ARTIST, MediaStore.Audio.Media.ALBUM, MediaStore.Audio.Media.DURATION, MediaStore.Audio.Media.TRACK, MediaStore.Audio.Media.YEAR, MediaStore.Audio.Media.DATE_ADDED};
        try (Cursor q = c.getContentResolver().query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, want, MediaStore.Audio.Media.IS_MUSIC + "!=0", null, MediaStore.Audio.Media.TITLE + " COLLATE NOCASE")) {
            while (q != null && q.moveToNext()) {
                String at = "https://" + Page.HOST;
                out.put(new JSONObject().put("id", q.getString(0)).put("title", known(q.getString(1))).put("artist", known(q.getString(2))).put("album", known(q.getString(3)))
                        .put("seconds", q.getLong(4) / 1000.0).put("track", q.getInt(5) % 1000).put("year", q.getInt(6)).put("added", q.getLong(7) * 1000)
                        .put("url", at + "/song/" + q.getString(0)).put("cover", at + "/cover/" + q.getString(0)));
            }
        }
        return out;
    }

    private static String known(String s) {
        return s == null || s.equals("<unknown>") ? "" : s;
    }
}
