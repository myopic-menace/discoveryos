package forge.app;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.widget.RemoteViews;
import java.time.LocalDate;

// <part>
/** The widget on the home screen. Press + to count a glass, anywhere else to open the app. */
public class WaterWidget extends AppWidgetProvider {
    static final String DRINK = "drink";

    static int today(Context c) {
        var k = c.getSharedPreferences("water", Context.MODE_PRIVATE);
        return LocalDate.now().toString().equals(k.getString("day", "")) ? k.getInt("glasses", 0) : 0;
    }

    /** Counts, and shows it in the app and on every copy of the widget. */
    static void drink(Context c, int more) {
        int n = Math.max(0, today(c) + more);
        c.getSharedPreferences("water", Context.MODE_PRIVATE).edit().putString("day", LocalDate.now().toString()).putInt("glasses", n).commit();
        draw(c);
    }

    static void draw(Context c) {
        RemoteViews v = new RemoteViews(c.getPackageName(), R.layout.water_widget);
        v.setTextViewText(R.id.number, today(c) + " of 8");
        v.setOnClickPendingIntent(R.id.add, PendingIntent.getBroadcast(c, 1, new Intent(c, WaterWidget.class).setAction(DRINK), PendingIntent.FLAG_IMMUTABLE));
        v.setOnClickPendingIntent(R.id.all, PendingIntent.getActivity(c, 2, new Intent(c, MainActivity.class), PendingIntent.FLAG_IMMUTABLE));
        AppWidgetManager.getInstance(c).updateAppWidget(new ComponentName(c, WaterWidget.class), v);
    }

    @Override public void onUpdate(Context c, AppWidgetManager m, int[] ids) { draw(c); }

    @Override public void onReceive(Context c, Intent i) {
        super.onReceive(c, i);
        if (DRINK.equals(i.getAction())) drink(c, 1);
        if (Intent.ACTION_DATE_CHANGED.equals(i.getAction())) draw(c);
    }
}
// </part>
