package forge.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.widget.EditText;
import android.widget.LinearLayout;

/** The second screen: one note, new or saved before. */
public class EditActivity extends Activity {
    private Store store;
    private long id;
    private EditText title, text;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        store = new Store(this);
        id = getIntent().getLongExtra("id", 0);
        Note n = store.get(id);

        LinearLayout page = Ui.page(this);
        Ui.add(page, Ui.text(this, n == null ? "New note" : "Change note", 32), 0);

        title = new EditText(this);
        title.setId(R.id.title);
        title.setHint("Title");
        title.setSingleLine(true);
        title.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        Ui.add(page, title, 16);

        text = new EditText(this);
        text.setId(R.id.text);
        text.setHint("What do you want to remember?");
        text.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        text.setMinLines(5);
        text.setGravity(Gravity.TOP);
        Ui.add(page, text, 8);

        if (n != null && saved == null) {
            title.setText(n.title());
            text.setText(n.text());
        }
        Ui.add(page, Ui.button(this, "Save", this::save), 16);
        if (n != null) Ui.add(page, Ui.button(this, "Delete", this::askDelete), 8);
    }

    private void save() {
        if (title.getText().toString().isBlank() && text.getText().toString().isBlank()) {
            text.setError("Write something first");
            return;
        }
        store.save(id, title.getText().toString(), text.getText().toString());
        finish();
    }

    private void askDelete() {
        new AlertDialog.Builder(this)
            .setTitle("Delete this note?")
            .setPositiveButton("Delete", (d, w) -> {
                store.delete(id);
                finish();
            })
            .setNegativeButton("Keep it", null)
            .show();
    }

    @Override protected void onDestroy() {
        store.close();
        super.onDestroy();
    }
}
