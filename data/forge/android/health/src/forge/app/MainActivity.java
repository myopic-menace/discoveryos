package forge.app;

import android.app.Activity;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.time.LocalDate;

// <part>
public class MainActivity extends Activity {
    @Override protected void onResume() { super.onResume(); show(); }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Health");
        if (!Health.here(this)) { Ui.add(page, Ui.text(this, "This phone has no Health Connect.", 16), 16); return; }
        if (!Health.may(this, Health.ASKED[0])) {
            Ui.add(page, Ui.text(this, "Steps and weight come from Health Connect. They stay on this phone.", 16), 16);
            Ui.add(page, Parts.main(Ui.button(this, "Allow it", () -> requestPermissions(Health.ASKED, 1))), 16);
            return;
        }
        TextView steps = Ui.text(this, "…", 40), weight = Ui.text(this, "…", 24);
        Ui.add(Parts.card(page, "Steps today"), steps, 4);
        LinearLayout card = Parts.card(page, "Weight");
        Ui.add(card, weight, 4);
        Health.steps(this, LocalDate.now(), n -> steps.setText(n < 0 ? "Not to be read" : String.format("%,d", n)));
        Health.weight(this, kg -> weight.setText(kg == null ? "None this month" : String.format("%.1f kg", kg)));
        if (!Health.may(this, Health.ASKED[2])) return;
        EditText kg = Parts.number(card, "Kilograms", "", true);
        Ui.add(card, Ui.button(this, "Save", () -> {
            if (!kg.getText().toString().matches("\\d{2,3}([.]\\d+)?")) { kg.setError("Like 71.5"); return; }
            Health.saveWeight(this, Double.parseDouble(kg.getText().toString()), ok -> { if (ok) show(); else kg.setError("It wasn't saved"); });
        }), 12);
    }
}
// </part>
