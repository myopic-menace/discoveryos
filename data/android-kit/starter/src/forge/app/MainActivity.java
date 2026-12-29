package forge.app;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.text.format.DateUtils;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.TextView;

/** The first screen: what was saved, newest first. */
public class MainActivity extends Activity {
    private Store store;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        store = new Store(this);
    }

    /** Drawn again each time it comes to the front, so changes from other screens show. */
    @Override protected void onResume() {
        super.onResume();
        show();
    }

    @Override protected void onDestroy() {
        store.close();
        super.onDestroy();
    }

    private void show() {
        LinearLayout page = Ui.page(this);
        Ui.add(page, Ui.text(this, "Notes", 32), 0);
        Ui.add(page, Ui.button(this, "New note", () -> open(0)), 16);
        var notes = store.all();
        if (notes.isEmpty()) {
            TextView none = Ui.text(this, "Nothing here yet. Your first note will show up on this page.", 16);
            none.setGravity(Gravity.CENTER);
            Ui.add(page, none, 64);
        }
        for (Note n : notes) Ui.add(page, card(n), 12);
    }

    private LinearLayout card(Note n) {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackgroundResource(R.drawable.card);
        int pad = Ui.dp(this, 16);
        card.setPadding(pad, pad, pad, pad);
        card.addView(Ui.text(this, n.heading(), 18));
        TextView when = Ui.text(this, DateUtils.getRelativeTimeSpanString(n.changed()).toString(), 14);
        when.setTextColor(Ui.color(this, android.R.attr.textColorSecondary));
        card.addView(when);
        card.setOnClickListener(v -> open(n.id()));
        return card;
    }

    private void open(long id) {
        startActivity(new Intent(this, EditActivity.class).putExtra("id", id));
    }
}
