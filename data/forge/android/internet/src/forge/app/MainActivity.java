package forge.app;

import android.app.Activity;
import android.os.Bundle;
import android.widget.LinearLayout;
import java.io.IOException;
import java.time.LocalDate;
import java.time.format.DateTimeFormatter;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONException;

// <part>
/** Shows what it got last time at once, gets it anew in the background, and says so when that fails. */
public class MainActivity extends Activity {
    private static final String ADDRESS = "https://api.open-meteo.com/v1/forecast?latitude=39.74&longitude=-104.99&daily=temperature_2m_max,temperature_2m_min&temperature_unit=fahrenheit&timezone=auto";
    private final ExecutorService work = Executors.newSingleThreadExecutor();
    private String said = "";
    private boolean busy;

    @Override protected void onCreate(Bundle saved) { super.onCreate(saved); refresh(); }

    private void refresh() {
        if (busy) return;
        busy = true;
        said = "Looking for news…";
        show();
        work.execute(() -> {
            String now;
            try {
                String json = Weather.get(ADDRESS);
                Weather.read(json); // only what can be read is kept
                getSharedPreferences("weather", MODE_PRIVATE).edit().putString("last", json).apply();
                now = "Up to date";
            } catch (IOException e) { now = "No connection. This is from last time."; }
            catch (JSONException e) { now = "The weather site sent something odd."; }
            String words = now;
            runOnUiThread(() -> { if (isDestroyed()) return; busy = false; said = words; show(); });
        });
    }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Weather");
        Ui.add(page, Parts.row(this, said, null, Parts.icon(this, R.drawable.ic_sun, "Look again", this::refresh), null), 8);
        try {
            LinearLayout card = Parts.card(page, "This week");
            for (Weather.Day d : Weather.read(getSharedPreferences("weather", MODE_PRIVATE).getString("last", "")))
                Ui.add(card, Parts.row(this, LocalDate.parse(d.day()).format(DateTimeFormatter.ofPattern("EEEE")), null, Ui.text(this, Math.round(d.high()) + "°  " + Math.round(d.low()) + "°", 16), null), 0);
        } catch (JSONException e) { /* nothing was ever kept: the line above says why */ }
    }

    @Override protected void onDestroy() { work.shutdownNow(); super.onDestroy(); }
}
// </part>
