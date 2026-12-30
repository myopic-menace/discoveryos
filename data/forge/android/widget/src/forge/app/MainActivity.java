package forge.app;

import android.app.Activity;
import android.appwidget.AppWidgetManager;
import android.content.ComponentName;
import android.widget.LinearLayout;
import android.widget.TextView;

// <part>
public class MainActivity extends Activity {
    @Override protected void onResume() { super.onResume(); show(); }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Water");
        LinearLayout card = Parts.card(page, "Today");
        TextView n = Ui.text(this, WaterWidget.today(this) + " of 8 glasses", 34);
        Ui.add(card, n, 8);
        Ui.add(card, Parts.main(Ui.button(this, "Drink a glass", () -> { WaterWidget.drink(this, 1); show(); })), 16);
        Ui.add(card, Ui.button(this, "Take one back", () -> { WaterWidget.drink(this, -1); show(); }), 8);
        AppWidgetManager m = getSystemService(AppWidgetManager.class);
        if (m != null && m.isRequestPinAppWidgetSupported())
            Ui.add(page, Ui.button(this, "Put it on the home screen", () -> m.requestPinAppWidget(new ComponentName(this, WaterWidget.class), null, null)), 16);
    }
}
// </part>
