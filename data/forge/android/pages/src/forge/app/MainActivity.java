package forge.app;

import android.app.Activity;
import android.os.Bundle;
import android.widget.LinearLayout;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

// <part>
/** Several pages in one activity: Today, Week and Settings, and a book's own page above Today. */
public class MainActivity extends Activity {
    private static final String[] NAMES = {"Today", "Week", "Settings"};
    private static final int[] ICONS = {R.drawable.ic_home, R.drawable.ic_chart, R.drawable.ic_settings};
    private int open;      // the page in the bar
    private String book;   // the book that is open above it, or null

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        // Kept when the phone is turned or Android closes the app in the background.
        if (saved != null) { open = saved.getInt("open"); book = saved.getString("book"); }
        show();
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putInt("open", open);
        out.putString("book", book);
    }

    private void show() {
        catchBack(book != null || open != 0);
        LinearLayout page = Parts.tabs(this, NAMES, ICONS, open, n -> { open = n; book = null; show(); });
        if (book != null) { showBook(page); return; }
        Parts.title(page, NAMES[open]);
        switch (open) {
            case 0 -> {
                LinearLayout card = Parts.card(page, "Reading now");
                for (String b : new String[] {"Emma", "Dune"}) Ui.add(card, Parts.row(this, b, "Open it", null, () -> { book = b; show(); }), 4);
            }
            case 1 -> Ui.add(Parts.card(page, "This week"), Ui.text(this, "3 hours read", 16), 8);
            default -> {
                var kept = getSharedPreferences("settings", MODE_PRIVATE);
                Parts.toggle(Parts.card(page, "Reminders"), "Remind me", "Every evening at eight", kept.getBoolean("remind", false), on -> kept.edit().putBoolean("remind", on).apply());
            }
        }
    }

    private void showBook(LinearLayout page) {
        LinearLayout top = Parts.row(this, book, null, null, null);
        top.addView(Parts.icon(this, R.drawable.ic_back, "Back", this::goBack), 0);
        Ui.add(page, top, 0);
        Ui.add(Parts.card(page, "About"), Ui.text(this, "Page 120 of 400", 16), 8);
    }

    private void goBack() {
        if (book != null) book = null; else open = 0;
        show();
    }

    /** The phone's back gesture: ours only while there is a page to go back to, else it leaves the app. */
    private OnBackInvokedCallback back;

    private void catchBack(boolean ours) {
        if (android.os.Build.VERSION.SDK_INT < 33) return; // onBackPressed below
        var d = getOnBackInvokedDispatcher();
        if (ours && back == null) d.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, back = this::goBack);
        if (!ours && back != null) { d.unregisterOnBackInvokedCallback(back); back = null; }
    }

    @Override public void onBackPressed() {
        if (book != null || open != 0) goBack(); else super.onBackPressed();
    }
}
// </part>
