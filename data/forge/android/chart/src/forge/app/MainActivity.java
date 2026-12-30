package forge.app;

import android.app.Activity;
import android.os.Bundle;
import android.widget.EditText;
import android.widget.LinearLayout;
import java.time.LocalDate;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;

public class MainActivity extends Activity {
    private boolean bars;

    @Override protected void onCreate(Bundle saved) { super.onCreate(saved); show(); }

    // <part>
    /** One number a day, kept under its date. A day without one counts as 0. */
    private void show() {
        var kept = getSharedPreferences("steps", MODE_PRIVATE);
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Steps");
        List<Chart.Point> days = new ArrayList<>();
        for (int back = 13; back >= 0; back--) {
            LocalDate d = LocalDate.now().minusDays(back);
            days.add(new Chart.Point(d.format(DateTimeFormatter.ofPattern("MMM d")), kept.getInt(d.toString(), 0)));
        }
        LinearLayout card = Parts.card(page, "Two weeks");
        Ui.add(card, new Chart(this, days, 8000, bars), 12);
        Ui.add(card, Ui.button(this, bars ? "Show a line" : "Show bars", () -> { bars = !bars; show(); }), 12);
        EditText steps = Parts.number(page, "Steps today", "", false);
        Ui.add(page, Parts.main(Ui.button(this, "Add", () -> {
            String s = steps.getText().toString(), today = LocalDate.now().toString();
            if (!s.matches("\\d{1,6}")) { steps.setError("How many?"); return; }
            kept.edit().putInt(today, kept.getInt(today, 0) + Integer.parseInt(s)).apply();
            show();
        })), 12);
    }
    // </part>
}
