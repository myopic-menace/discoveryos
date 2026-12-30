package app.discovery.shell;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.ContentUris;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.MediaPlayer;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.net.Uri;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;
import android.provider.MediaStore;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;

/**
 * Plays a list of songs with the screen off, with buttons in the notification,
 * on headphones and on the lock screen. The list and the place in it are kept,
 * so a book read aloud goes on where it stopped.
 */
public class Music extends Service {
    private static final String CHANNEL = "music";
    private static Music on;

    private JSONArray list = new JSONArray();
    private int index, failed;
    private boolean repeat, ready, want, resume;
    private float speed = 1;
    private double startAt;
    /** On its way to a place in the song: that is where it is, though the player still says the old one. */
    private double seeking = -1;
    private MediaPlayer player;
    private MediaSession session;
    private AudioFocusRequest focus;
    private Bitmap cover;
    private long still;
    private int lastPlace;
    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            pause();
        }
    };

    // ---------------------------------------------------------------- what the page asks

    private static File kept(Context c) {
        return new File(c.getFilesDir(), "music.json");
    }

    static void play(Context c, JSONArray songs, int start, JSONObject more) throws IOException, JSONException, Calls.Said {
        if (songs.length() == 0) {
            throw new Calls.Said("There is nothing to play.");
        }
        int i = Math.max(0, Math.min(start, songs.length() - 1));
        Kept.write(kept(c), new JSONObject().put("list", songs).put("index", i).put("at", more.optDouble("at", 0)).put("repeat", more.optBoolean("repeat")).put("speed", more.optDouble("speed", 1)).toString());
        begin(c, "play");
    }

    private static void begin(Context c, String what) throws Calls.Said {
        try {
            c.startForegroundService(new Intent(c, Music.class).setAction(what));
        } catch (IllegalStateException e) {
            throw new Calls.Said("Music can only be started while the app is open.");
        }
    }

    static Object call(Context c, String what, double n) throws Calls.Said {
        if (what.equals("state")) {
            return on != null ? on.state() : before(c);
        }
        if (on == null) {
            if (what.equals("resume") && kept(c).exists()) {
                begin(c, "resume");
                return true;
            }
            return false;
        }
        on.act(what, n);
        return true;
    }

    /** What was playing last, before anything plays now. */
    private static JSONObject before(Context c) {
        try {
            JSONObject k = new JSONObject(Kept.read(kept(c)));
            JSONObject s = k.getJSONArray("list").getJSONObject(k.getInt("index"));
            return about(s).put("playing", false).put("index", k.getInt("index")).put("count", k.getJSONArray("list").length()).put("at", k.optDouble("at", 0)).put("length", k.optDouble("length", 0));
        } catch (IOException | JSONException e) {
            try {
                return about(new JSONObject()).put("playing", false).put("index", 0).put("count", 0).put("at", 0).put("length", 0);
            } catch (JSONException never) {
                return new JSONObject();
            }
        }
    }

    private static JSONObject about(JSONObject s) throws JSONException {
        return new JSONObject().put("id", s.optString("id")).put("title", s.optString("title")).put("artist", s.optString("artist")).put("album", s.optString("album"));
    }

    private JSONObject state() {
        try {
            return about(song()).put("playing", want).put("index", index).put("count", list.length()).put("at", at()).put("length", ready ? Math.max(0, player.getDuration()) / 1000.0 : 0);
        } catch (JSONException e) {
            return new JSONObject();
        }
    }

    /** The app is on the screen again: it hears where the music is. */
    static void show() {
        if (on != null) {
            on.tell();
        }
    }

    private void tell() {
        if (Page.shown != null) {
            Page.shown.tell("music", state());
        }
    }

    // ---------------------------------------------------------------- playing

    private JSONObject song() {
        JSONObject s = list.optJSONObject(index);
        return s == null ? new JSONObject() : s;
    }

    private double at() {
        return seeking >= 0 ? seeking : ready ? player.getCurrentPosition() / 1000.0 : startAt;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        on = this;
        getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel(CHANNEL, "Music", NotificationManager.IMPORTANCE_LOW));
        session = new MediaSession(this, "music");
        session.setCallback(new MediaSession.Callback() {
            @Override
            public void onPlay() {
                act("resume", 0);
            }

            @Override
            public void onPause() {
                act("pause", 0);
            }

            @Override
            public void onSkipToNext() {
                act("next", 0);
            }

            @Override
            public void onSkipToPrevious() {
                act("previous", 0);
            }

            @Override
            public void onSeekTo(long ms) {
                act("seek", ms / 1000.0);
            }

            @Override
            public void onStop() {
                act("stop", 0);
            }
        });
        session.setActive(true);
        IntentFilter noisy = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(unplugged, noisy, RECEIVER_EXPORTED);
        } else {
            registerReceiver(unplugged, noisy);
        }
        Page.UI.postDelayed(tick, 1000);
    }

    @Override
    public int onStartCommand(Intent i, int flags, int id) {
        String what = i == null || i.getAction() == null ? "" : i.getAction();
        boolean fresh = what.equals("play") || list.length() == 0;
        if (fresh) {
            try {
                JSONObject k = new JSONObject(Kept.read(kept(this)));
                list = k.getJSONArray("list");
                index = Math.max(0, Math.min(k.getInt("index"), list.length() - 1));
                repeat = k.optBoolean("repeat");
                speed = (float) Math.max(0.5, Math.min(3, k.optDouble("speed", 1)));
                startAt = k.optDouble("at", 0);
            } catch (IOException | JSONException e) {
                list = new JSONArray();
            }
        }
        // Android wants the notification within seconds, whatever was asked.
        front();
        if (list.length() == 0) {
            finish();
        } else if (fresh) {
            failed = 0;
            want = !what.equals("pause") && !what.equals("stop") && listen();
            if (what.equals("next") || what.equals("previous")) {
                step(what.equals("next") ? 1 : -1);
            } else {
                load();
            }
        } else {
            act(what, 0);
        }
        return START_NOT_STICKY;
    }

    private void act(String what, double n) {
        switch (what) {
            case "toggle":
                act(want ? "pause" : "resume", 0);
                return;
            case "pause":
                pause();
                return;
            case "resume":
                failed = 0;
                if (listen()) {
                    want = true;
                    if (player == null) {
                        load();
                    } else {
                        go();
                    }
                    front();
                }
                break;
            case "next":
                failed = 0;
                step(1);
                return;
            case "previous":
                failed = 0;
                // Back to the start of this song first, as every player does.
                if (at() > 4) {
                    act("seek", 0);
                } else {
                    step(-1);
                }
                return;
            case "seek":
                if (ready) {
                    seek(n);
                } else {
                    startAt = n;
                }
                still = 0;
                break;
            case "stop":
                want = false;
                keep();
                changed();
                finish();
                return;
            default:
                return;
        }
        changed();
    }

    private void seek(double to) {
        seeking = Math.max(0, to);
        player.seekTo((long) (seeking * 1000), MediaPlayer.SEEK_CLOSEST);
    }

    private void step(int by) {
        int to = index + by;
        if (to >= list.length() && !repeat) {
            pause();
            return;
        }
        index = Math.floorMod(Math.max(to, repeat ? to : 0), list.length());
        startAt = 0;
        load();
    }

    private void load() {
        close();
        JSONObject s = song();
        cover = null;
        try {
            MediaPlayer p = new MediaPlayer();
            player = p;
            p.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build());
            p.setWakeMode(this, PowerManager.PARTIAL_WAKE_LOCK);
            p.setOnPreparedListener(x -> {
                if (player != p) {
                    return;
                }
                ready = true;
                if (startAt > 0 && startAt * 1000 < p.getDuration() - 1000) {
                    seek(startAt);
                }
                go();
                keep();
                changed();
            });
            p.setOnSeekCompleteListener(x -> {
                if (player == p) {
                    seeking = -1;
                    changed();
                }
            });
            p.setOnCompletionListener(x -> {
                if (player == p) {
                    ended();
                }
            });
            p.setOnErrorListener((x, a, b) -> {
                if (player == p) {
                    broken();
                }
                return true;
            });
            source(p, s.optString("url"));
            p.prepareAsync();
        } catch (IOException | RuntimeException e) {
            Page.UI.post(this::broken);
        }
        String art = s.optString("cover");
        int n = index;
        if (!art.isEmpty()) {
            new Thread(() -> {
                Bitmap b = Serve.at(this, art);
                Page.UI.post(() -> {
                    if (n == index && on == this) {
                        cover = b;
                        changed();
                    }
                });
            }).start();
        }
        changed();
    }

    private void source(MediaPlayer p, String url) throws IOException {
        Uri u = Uri.parse(url);
        if (Page.HOST.equals(u.getHost()) && u.getPathSegments().size() > 1) {
            String id = u.getPathSegments().get(1);
            if (u.getPathSegments().get(0).equals("song")) {
                p.setDataSource(this, ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, Long.parseLong(id)));
            } else {
                p.setDataSource(Kept.file(this, id).getPath());
            }
        } else if ("https".equals(u.getScheme())) {
            p.setDataSource(url);
        } else {
            throw new IOException("not a song");
        }
    }

    /** A song that can't be played is passed over, but not a whole list of them for ever. */
    private void broken() {
        ready = false;
        if (++failed >= Math.min(list.length(), 10)) {
            want = false;
            changed();
            finish();
        } else {
            step(1);
        }
    }

    private void ended() {
        failed = 0;
        if (index + 1 < list.length() || repeat) {
            step(1);
        } else {
            index = 0;
            startAt = 0;
            want = false;
            load();
        }
    }

    private void go() {
        if (!ready || !want) {
            return;
        }
        player.start();
        if (speed != 1) {
            player.setPlaybackParams(player.getPlaybackParams().setSpeed(speed));
        }
        still = 0;
    }

    private void pause() {
        want = false;
        if (ready && player.isPlaying()) {
            player.pause();
        }
        keep();
        changed();
        rest();
    }

    /** Paused for ten minutes, it lets go; play in the notification brings it back. */
    private void rest() {
        Page.UI.removeCallbacks(tired);
        Page.UI.postDelayed(tired, 600_000);
    }

    private final Runnable tired = () -> {
        if (!want && on == this) {
            stopForeground(STOP_FOREGROUND_DETACH);
            stopSelf();
        }
    };

    private final Runnable tick = new Runnable() {
        private int n;

        @Override
        public void run() {
            if (on != Music.this) {
                return;
            }
            Page.UI.postDelayed(this, 1000);
            if (!want || !ready || seeking >= 0) {
                return;
            }
            int now = player.getCurrentPosition(), all = player.getDuration();
            // Some phones never say that a song is over: it stands still at its end.
            still = now == lastPlace ? still + 1 : 0;
            lastPlace = now;
            if (still >= 3 && all > 0 && all - now < 5000) {
                still = 0;
                ended();
                return;
            }
            if (++n % 15 == 0) {
                keep();
            }
            if (Page.shown != null && Page.shown.on.front()) {
                tell();
            }
        }
    };

    private void keep() {
        try {
            Kept.write(kept(this), new JSONObject().put("list", list).put("index", index).put("at", at()).put("length", ready ? player.getDuration() / 1000.0 : 0).put("repeat", repeat).put("speed", speed).toString());
        } catch (IOException | JSONException e) {
            // The place is lost, the music goes on.
        }
    }

    /** Other sounds: a call or another player stops the music, a call's end starts it again. */
    private boolean listen() {
        AudioManager m = getSystemService(AudioManager.class);
        if (focus == null) {
            focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()).setOnAudioFocusChangeListener(f -> {
                if (f == AudioManager.AUDIOFOCUS_GAIN) {
                    if (resume) {
                        resume = false;
                        act("resume", 0);
                    }
                } else if (f == AudioManager.AUDIOFOCUS_LOSS || f == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                    boolean was = want;
                    pause();
                    resume = was && f == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT;
                }
            }, Page.UI).build();
        }
        resume = false;
        return m.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
    }

    // ---------------------------------------------------------------- the notification

    private PendingIntent press(String what) {
        return PendingIntent.getForegroundService(this, 0, new Intent(this, Music.class).setAction(what), PendingIntent.FLAG_IMMUTABLE);
    }

    private Notification.Action button(int icon, String name, String what) {
        return new Notification.Action.Builder(Icon.createWithResource(this, icon), name, press(what)).build();
    }

    private Notification card() {
        JSONObject s = song();
        Intent open = new Intent(this, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        return new Notification.Builder(this, CHANNEL)
                .setSmallIcon(app.discovery.placeholder.R.drawable.note)
                .setContentTitle(s.optString("title"))
                .setContentText(s.optString("artist"))
                .setLargeIcon(cover)
                .setOngoing(want)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setContentIntent(PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .setDeleteIntent(press("stop"))
                .addAction(button(android.R.drawable.ic_media_previous, "Previous", "previous"))
                .addAction(want ? button(android.R.drawable.ic_media_pause, "Pause", "pause") : button(android.R.drawable.ic_media_play, "Play", "resume"))
                .addAction(button(android.R.drawable.ic_media_next, "Next", "next"))
                .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0, 1, 2))
                .build();
    }

    private void front() {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(7, card(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(7, card());
            }
        } catch (IllegalStateException e) {
            // Started from too far in the background: it plays while Android lets it.
        }
    }

    private void changed() {
        if (on != this) {
            return;
        }
        JSONObject s = song();
        MediaMetadata.Builder m = new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, s.optString("title")).putString(MediaMetadata.METADATA_KEY_ARTIST, s.optString("artist")).putString(MediaMetadata.METADATA_KEY_ALBUM, s.optString("album"));
        if (ready) {
            m.putLong(MediaMetadata.METADATA_KEY_DURATION, player.getDuration());
        }
        if (cover != null) {
            m.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover);
        }
        session.setMetadata(m.build());
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO | PlaybackState.ACTION_STOP)
                .setState(want ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, (long) (at() * 1000), want ? speed : 0).build());
        getSystemService(NotificationManager.class).notify(7, card());
        tell();
    }

    private void close() {
        ready = false;
        seeking = -1;
        lastPlace = -1;
        still = 0;
        if (player != null) {
            player.release();
            player = null;
        }
    }

    private void finish() {
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override
    public void onTaskRemoved(Intent i) {
        if (!want) {
            finish();
        }
    }

    @Override
    public void onDestroy() {
        if (want) {
            keep();
        }
        on = null;
        close();
        Page.UI.removeCallbacks(tick);
        Page.UI.removeCallbacks(tired);
        unregisterReceiver(unplugged);
        if (focus != null) {
            getSystemService(AudioManager.class).abandonAudioFocusRequest(focus);
        }
        session.release();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }
}
