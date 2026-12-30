package forge.app;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationManager;
import android.app.TimePickerDialog;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.text.format.DateFormat;
import android.widget.LinearLayout;
import java.util.Calendar;

// <part>
public class MainActivity extends Activity {
    @Override protected void onResume() { super.onResume(); show(); }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Reading");
        LinearLayout card = Parts.card(page, "Reminder");
        int at = Reminder.at(this);
        Parts.toggle(card, "Remind me", "Once a day", at >= 0, on -> {
            Reminder.set(this, on ? 20 * 60 : -1);
            if (on && Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
                requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 1);
            show();
        });
        if (at < 0) return;
        Ui.add(card, Parts.row(this, "Time", clock(at), null, () -> new TimePickerDialog(this, (v, h, m) -> { Reminder.set(this, h * 60 + m); show(); }, at / 60, at % 60, DateFormat.is24HourFormat(this)).show()), 4);
        Ui.add(card, Ui.button(this, "Show one now", () -> Reminder.show(this, "Time to read", "This is how it looks.")), 12);
        // Said no: the phone doesn't ask twice, so lead to its settings.
        if (!getSystemService(NotificationManager.class).areNotificationsEnabled())
            Ui.add(card, Parts.row(this, "Notifications are off for this app", "Press to allow them", null,
                () -> startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName()))), 8);
    }

    /** "8:00 PM", the way the phone writes it. */
    private String clock(int minutes) {
        Calendar c = Calendar.getInstance();
        c.set(Calendar.HOUR_OF_DAY, minutes / 60);
        c.set(Calendar.MINUTE, minutes % 60);
        return DateFormat.getTimeFormat(this).format(c.getTime());
    }

    @Override public void onRequestPermissionsResult(int code, String[] asked, int[] said) { show(); }
}
// </part>
