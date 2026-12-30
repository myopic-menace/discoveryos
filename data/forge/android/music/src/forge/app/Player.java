package forge.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.MediaPlayer;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.net.Uri;
import android.os.Binder;
import android.os.IBinder;
import android.os.PowerManager;
import java.io.IOException;
import java.util.List;

// <part>
/** Plays on with the screen off, and shows in the notifications, on the lock screen, on headphones and in the car. */
public class Player extends Service {
    record Song(Uri file, String title, String artist) {}

    final class Here extends Binder { Player player() { return Player.this; } }

    Runnable changed = () -> {};
    private List<Song> queue = List.of();
    private int at;
    private MediaPlayer sound;
    private boolean ready, wants;
    private MediaSession session;
    private AudioManager audio;
    private AudioFocusRequest focus;
    /** Headphones pulled out: stop, don't go on aloud. */
    private final BroadcastReceiver loud = new BroadcastReceiver() { @Override public void onReceive(Context c, Intent i) { pause(); } };

    @Override public IBinder onBind(Intent i) { return new Here(); }

    @Override public void onCreate() {
        getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel("music", "Music", NotificationManager.IMPORTANCE_LOW));
        audio = getSystemService(AudioManager.class);
        var music = new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build();
        // Another app plays, or a call comes in. Android turns us down by itself for short sounds.
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(music).setOnAudioFocusChangeListener(f -> {
            if (f == AudioManager.AUDIOFOCUS_LOSS) pause();
            else if (f == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT && ready) { sound.pause(); say(); }
            else if (f == AudioManager.AUDIOFOCUS_GAIN && wants && ready) { sound.start(); say(); }
        }).build();
        sound = new MediaPlayer();
        sound.setAudioAttributes(music);
        sound.setWakeMode(this, PowerManager.PARTIAL_WAKE_LOCK);
        sound.setOnPreparedListener(p -> { ready = true; if (wants) p.start(); say(); });
        sound.setOnCompletionListener(p -> { if (at + 1 < queue.size()) skip(1); else pause(); });
        sound.setOnErrorListener((p, a, b) -> { ready = false; if (at + 1 < queue.size()) skip(1); else pause(); return true; });
        session = new MediaSession(this, "music");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { go(); }
            @Override public void onPause() { pause(); }
            @Override public void onSkipToNext() { skip(1); }
            @Override public void onSkipToPrevious() { skip(-1); }
            @Override public void onSeekTo(long ms) { if (ready) { sound.seekTo(ms, MediaPlayer.SEEK_CLOSEST); say(); } }
        });
        session.setActive(true);
        registerReceiver(loud, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), RECEIVER_NOT_EXPORTED);
    }

    Song now() { return queue.isEmpty() ? null : queue.get(at); }
    boolean plays() { return ready && sound.isPlaying(); }

    void play(List<Song> songs, int first) { queue = List.copyOf(songs); at = first; load(); }

    void skip(int by) {
        if (queue.isEmpty()) return;
        // Back within a song goes to its start first, as everywhere.
        if (by < 0 && ready && sound.getCurrentPosition() > 3000) { sound.seekTo(0); say(); return; }
        at = Math.max(0, Math.min(queue.size() - 1, at + by));
        load();
    }

    private void load() {
        wants = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        ready = false;
        sound.reset();
        try { sound.setDataSource(this, now().file()); sound.prepareAsync(); } catch (IOException | SecurityException e) { wants = false; }
        say();
    }

    void go() {
        if (!ready) return;
        wants = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        if (wants) sound.start();
        say();
    }

    void pause() { wants = false; if (ready && sound.isPlaying()) sound.pause(); say(); }

    /** Tells the phone, the notification and the open screen what is going on. */
    private void say() {
        Song s = now();
        if (s == null) return;
        session.setMetadata(new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, s.title()).putString(MediaMetadata.METADATA_KEY_ARTIST, s.artist()).putLong(MediaMetadata.METADATA_KEY_DURATION, ready ? sound.getDuration() : -1).build());
        session.setPlaybackState(new PlaybackState.Builder().setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO)
            .setState(plays() ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, ready ? sound.getCurrentPosition() : 0, 1).build());
        Notification n = new Notification.Builder(this, "music").setSmallIcon(R.drawable.ic_music).setContentTitle(s.title()).setContentText(s.artist())
            .setContentIntent(PendingIntent.getActivity(this, 1, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE)).setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken())).build();
        if (wants) { startForegroundService(new Intent(this, Player.class)); startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK); }
        else { stopForeground(STOP_FOREGROUND_DETACH); getSystemService(NotificationManager.class).notify(1, n); }
        changed.run();
    }

    @Override public int onStartCommand(Intent i, int flags, int id) { return START_NOT_STICKY; }

    @Override public void onDestroy() {
        unregisterReceiver(loud);
        audio.abandonAudioFocusRequest(focus);
        session.release();
        sound.release();
        getSystemService(NotificationManager.class).cancel(1);
    }
}
// </part>
