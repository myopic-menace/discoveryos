package forge.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.Toast;
import java.io.IOException;
import java.io.OutputStream;
import java.time.LocalDate;
import java.util.TreeMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONException;
import org.json.JSONObject;

// <part>
/** Save everything into a file the person chooses, bring it back, and share words. Needs no permission. */
public class MainActivity extends Activity {
    private static final int SAVE = 1, OPEN = 2;
    private final ExecutorService work = Executors.newSingleThreadExecutor();

    @Override protected void onCreate(Bundle saved) { super.onCreate(saved); show(); }

    /** What is kept, as one JSON object: {"2026-12-30": 71.5}. */
    private JSONObject all() {
        try { return new JSONObject(getSharedPreferences("weights", MODE_PRIVATE).getString("all", "{}")); } catch (JSONException e) { return new JSONObject(); }
    }
    private void keep(JSONObject o) { getSharedPreferences("weights", MODE_PRIVATE).edit().putString("all", o.toString()).apply(); }

    private void askSave() {
        open(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/json").putExtra(Intent.EXTRA_TITLE, "weights-" + LocalDate.now() + ".json"), SAVE);
    }
    private void askOpen() { open(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), OPEN); }

    private void share() {
        var words = new StringBuilder();
        rows().forEach((day, kg) -> words.append(day).append(": ").append(kg).append(" kg\n"));
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, words.toString()), "Share"));
    }

    private void open(Intent i, int code) {
        try { startActivityForResult(i, code); } catch (android.content.ActivityNotFoundException e) { say("No app here can do that"); }
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        if (result != RESULT_OK || data == null || data.getData() == null) return;
        Uri file = data.getData();
        String words = code == SAVE ? all().toString() : null;
        work.execute(() -> {
            String done;
            try { done = code == SAVE ? write(file, words) : read(file); }
            catch (IOException | SecurityException e) { done = "That file couldn't be " + (code == SAVE ? "written" : "read"); }
            catch (JSONException e) { done = "That file isn't from this app"; }
            String said = done;
            runOnUiThread(() -> { if (!isDestroyed()) { say(said); show(); } });
        });
    }

    private String write(Uri file, String words) throws IOException {
        try (OutputStream o = getContentResolver().openOutputStream(file, "wt")) { o.write(words.getBytes("UTF-8")); }
        return "Saved";
    }

    /** All of it is checked before anything is kept; days that are there already stay as they are. */
    private String read(Uri file) throws IOException, JSONException {
        JSONObject in, now = all();
        try (var i = getContentResolver().openInputStream(file)) { in = new JSONObject(new String(i.readAllBytes(), "UTF-8")); }
        int added = 0;
        for (String day : (Iterable<String>) in::keys) {
            double kg = in.getDouble(day);
            if (!day.matches("\\d{4}-\\d\\d-\\d\\d")) throw new JSONException(day);
            if (!now.has(day)) { now.put(day, kg); added++; }
        }
        keep(now);
        return added + " added";
    }

    private void say(String words) { Toast.makeText(this, words, Toast.LENGTH_LONG).show(); }

    private TreeMap<String, Double> rows() {
        TreeMap<String, Double> l = new TreeMap<>(java.util.Comparator.reverseOrder());
        JSONObject o = all();
        for (String day : (Iterable<String>) o::keys) l.put(day, o.optDouble(day));
        return l;
    }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Weight");
        EditText kg = Parts.number(page, "Kilograms today", "", true);
        Ui.add(page, Parts.main(Ui.button(this, "Keep", () -> {
            try { keep(all().put(LocalDate.now().toString(), Double.parseDouble(kg.getText().toString()))); show(); }
            catch (NumberFormatException | JSONException e) { kg.setError("A number, like 71.5"); }
        })), 12);
        LinearLayout list = Parts.card(page, "All days");
        rows().forEach((day, n) -> Ui.add(list, Parts.row(this, n + " kg", day, null, null), 0));
        if (all().length() == 0) Ui.add(list, Parts.soft(this, "Nothing yet."), 8);
        Ui.add(page, Ui.button(this, "Save a copy", this::askSave), 16);
        Ui.add(page, Ui.button(this, "Bring back a copy", this::askOpen), 8);
        Ui.add(page, Ui.button(this, "Share", this::share), 8);
    }

    @Override protected void onDestroy() { work.shutdown(); super.onDestroy(); }
}
// </part>
