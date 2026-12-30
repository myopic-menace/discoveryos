package forge.app;

import android.app.Activity;
import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;

// <part>
public class MainActivity extends Activity {
    private GameView game;
    private Button play;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        LinearLayout page = Parts.still(this);
        Parts.title(page, "Dodge");
        game = new GameView(this, w -> {
            var kept = getPreferences(MODE_PRIVATE);
            int best = Math.max(kept.getInt("best", 0), (int) w.time);
            kept.edit().putInt("best", best).apply();
            play.setText("Again. Best: " + best + " seconds");
            play.setEnabled(true);
        });
        Parts.fill(page, game);
        play = Parts.main(Ui.button(this, "Play", null));
        play.setOnClickListener(v -> { play.setEnabled(false); play.setText("Slide your finger to steer"); game.play(new World(System.nanoTime())); });
        Ui.add(page, play, 12);
    }

    @Override protected void onResume() { super.onResume(); game.go(); }
    @Override protected void onPause() { game.stop(); super.onPause(); }
}
// </part>
