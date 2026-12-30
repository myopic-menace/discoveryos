package forge.app;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.location.Location;
import android.location.LocationManager;
import android.os.Bundle;
import android.widget.LinearLayout;
import java.time.LocalDate;

// <part>
/** Steps today from the phone's own counter, and where the phone is. */
public class MainActivity extends Activity implements SensorEventListener {
    private static final int STEPS = 1, PLACE = 2;
    private SensorManager sensors;
    private Sensor counter;
    private String place = "";

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        sensors = getSystemService(SensorManager.class);
        counter = sensors.getDefaultSensor(Sensor.TYPE_STEP_COUNTER); // null: this phone has none
    }

    private boolean may(String what) { return checkSelfPermission(what) == PackageManager.PERMISSION_GRANTED; }

    @Override protected void onResume() {
        super.onResume();
        if (counter != null && may(Manifest.permission.ACTIVITY_RECOGNITION)) sensors.registerListener(this, counter, SensorManager.SENSOR_DELAY_UI);
        show();
    }
    @Override protected void onPause() { sensors.unregisterListener(this); super.onPause(); }

    /** The counter counts since the phone was started, so remember where the day began. */
    static int today(int count, String day, String keptDay, int begun, int soFar) {
        if (!day.equals(keptDay)) return 0;          // the first look of a new day
        return count < begun ? soFar + count : count - begun; // smaller: the phone was started anew
    }

    @Override public void onSensorChanged(SensorEvent e) {
        var k = getSharedPreferences("steps", MODE_PRIVATE);
        int count = (int) e.values[0], begun = k.getInt("begun", count), n = today(count, LocalDate.now().toString(), k.getString("day", ""), begun, k.getInt("n", 0));
        k.edit().putString("day", LocalDate.now().toString()).putInt("begun", count - n).putInt("n", n).apply();
        show();
    }
    @Override public void onAccuracyChanged(Sensor s, int a) {}

    private void findPlace() {
        if (!may(Manifest.permission.ACCESS_COARSE_LOCATION)) { requestPermissions(new String[] {Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION}, PLACE); return; }
        LocationManager m = getSystemService(LocationManager.class);
        if (!m.isLocationEnabled()) { place = "Location is switched off on this phone."; show(); return; }
        place = "Looking…";
        show();
        m.getCurrentLocation(LocationManager.FUSED_PROVIDER, null, getMainExecutor(), l -> { place = l == null ? "Not found. Try near a window." : words(l); if (!isDestroyed()) show(); });
    }
    private static String words(Location l) { return String.format("%.4f, %.4f, within %.0f meters", l.getLatitude(), l.getLongitude(), l.getAccuracy()); }

    @Override public void onRequestPermissionsResult(int code, String[] asked, int[] said) {
        if (code == PLACE) { if (may(Manifest.permission.ACCESS_COARSE_LOCATION)) findPlace(); else { place = "Allow location in the phone's settings for this."; show(); } }
    }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Out and about");
        LinearLayout steps = Parts.card(page, "Steps today");
        if (counter == null) Ui.add(steps, Parts.soft(this, "This phone can't count steps."), 8);
        else if (!may(Manifest.permission.ACTIVITY_RECOGNITION)) Ui.add(steps, Ui.button(this, "Count my steps", () -> requestPermissions(new String[] {Manifest.permission.ACTIVITY_RECOGNITION}, STEPS)), 8);
        else Ui.add(steps, Ui.text(this, String.format("%,d", getSharedPreferences("steps", MODE_PRIVATE).getInt("n", 0)), 40), 4);
        LinearLayout where = Parts.card(page, "Where I am");
        if (!place.isEmpty()) Ui.add(where, Ui.text(this, place, 16), 8);
        Ui.add(where, Ui.button(this, "Find me", this::findPlace), 8);
    }
}
// </part>
