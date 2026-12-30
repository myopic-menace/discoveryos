package forge.app;

import android.Manifest;
import android.app.Activity;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.widget.LinearLayout;
import android.widget.TextView;

// <part>
public class MainActivity extends Activity {
    private final Handler clock = new Handler(Looper.getMainLooper());
    private TextView time;

    @Override protected void onResume() { super.onResume(); show(); }
    @Override protected void onPause() { clock.removeCallbacksAndMessages(null); super.onPause(); }

    private void show() {
        clock.removeCallbacksAndMessages(null);
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Egg timer");
        if (Ring.left(this) == 0) {
            for (int m : new int[] {3, 6, 9}) Ui.add(page, Ui.button(this, m + " min", () -> {
                if (Build.VERSION.SDK_INT >= 33) requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 1);
                Ring.start(this, m * 60_000L);
                show();
            }), 12);
            return;
        }
        time = Ui.text(this, "", 72);
        time.setTypeface(getResources().getFont(R.font.jost_light));
        time.setGravity(android.view.Gravity.CENTER);
        Ui.add(page, time, 48);
        Ui.add(page, Parts.main(Ring.runs(this) ? Ui.button(this, "Pause", () -> { Ring.pause(this); show(); }) : Ui.button(this, "Go on", () -> { Ring.start(this, Ring.left(this)); show(); })), 32);
        Ui.add(page, Ui.button(this, "Stop", () -> { Ring.stop(this); show(); }), 8);
        tick();
    }

    private void tick() {
        long left = Ring.left(this), s = (left + 999) / 1000;
        if (left == 0) { show(); return; }
        time.setText(String.format("%d:%02d", s / 60, s % 60));
        if (Ring.runs(this)) clock.postDelayed(this::tick, 200);
    }
}
// </part>
