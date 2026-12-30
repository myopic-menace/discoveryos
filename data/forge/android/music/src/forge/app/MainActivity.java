package forge.app;

import android.Manifest;
import android.app.Activity;
import android.content.ComponentName;
import android.content.ContentUris;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.os.Build;
import android.os.IBinder;
import android.provider.MediaStore;
import android.widget.LinearLayout;
import java.util.ArrayList;
import java.util.List;

/** The songs on the phone, and what is playing. */
public class MainActivity extends Activity implements ServiceConnection {
    private static final String MAY = Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_AUDIO : Manifest.permission.READ_EXTERNAL_STORAGE;

    // <part>
    private Player player; // null until the service answers

    @Override protected void onStart() { super.onStart(); bindService(new Intent(this, Player.class), this, Context.BIND_AUTO_CREATE); show(); }
    @Override protected void onStop() { if (player != null) player.changed = () -> {}; player = null; unbindService(this); super.onStop(); }
    @Override public void onServiceConnected(ComponentName n, IBinder b) { if (b instanceof Player.Here h) { player = h.player(); player.changed = this::show; show(); } }
    @Override public void onServiceDisconnected(ComponentName n) { player = null; }

    private List<Player.Song> songs() {
        List<Player.Song> l = new ArrayList<>();
        var all = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI;
        try (Cursor c = getContentResolver().query(all, new String[] {"_id", "title", "artist"}, "is_music != 0", null, "title COLLATE NOCASE")) {
            while (c != null && c.moveToNext()) l.add(new Player.Song(ContentUris.withAppendedId(all, c.getLong(0)), c.getString(1), c.getString(2)));
        }
        return l;
    }
    // </part>

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Music");
        if (checkSelfPermission(MAY) != PackageManager.PERMISSION_GRANTED) {
            Ui.add(page, Parts.main(Ui.button(this, "Show the songs on this phone", () -> requestPermissions(new String[] {MAY}, 1))), 16);
            return;
        }
        if (player != null && player.now() != null) {
            LinearLayout now = Parts.card(page, "Playing");
            Ui.add(now, Parts.row(this, player.now().title(), player.now().artist(), null, null), 4);
            LinearLayout keys = new LinearLayout(this);
            keys.addView(Parts.icon(this, R.drawable.ic_rewind, "Back", () -> player.skip(-1)));
            keys.addView(player.plays() ? Parts.icon(this, R.drawable.ic_pause, "Pause", player::pause) : Parts.icon(this, R.drawable.ic_play, "Play", player::go));
            keys.addView(Parts.icon(this, R.drawable.ic_forward, "Next", () -> player.skip(1)));
            Ui.add(now, keys, 8);
        }
        List<Player.Song> all = songs();
        LinearLayout list = Parts.card(page, "Songs"); // hundreds: use the topic "list"
        for (int i = 0; i < all.size(); i++) {
            int n = i;
            Ui.add(list, Parts.row(this, all.get(i).title(), all.get(i).artist(), null, () -> { if (player != null) player.play(all, n); }), 0);
        }
        if (all.isEmpty()) Ui.add(list, Parts.soft(this, "No music on this phone yet."), 8);
    }

    @Override public void onRequestPermissionsResult(int code, String[] asked, int[] said) { show(); }
}
