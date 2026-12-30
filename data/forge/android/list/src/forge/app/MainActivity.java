package forge.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.TextView;
import java.util.List;

// <part>
/** A list with thousands of rows, a search, an order, and Undo. */
public class MainActivity extends Activity {
    private Store store;
    private List<Store.Recipe> found = List.of();
    private EditText search;
    private TextView count;
    private boolean quickest;

    /** Only the rows in sight exist. A row that left the screen comes back as `old`, to be filled anew. */
    private final BaseAdapter rows = new BaseAdapter() {
        @Override public int getCount() { return found.size(); }
        @Override public Store.Recipe getItem(int i) { return found.get(i); }
        @Override public long getItemId(int i) { return found.get(i).id(); }
        @Override public View getView(int i, View old, ViewGroup in) {
            Store.Recipe r = getItem(i);
            LinearLayout row = old != null ? (LinearLayout) old : Parts.row(MainActivity.this, "", "", null, null);
            LinearLayout words = (LinearLayout) row.getChildAt(0);
            ((TextView) words.getChildAt(0)).setText(r.name());
            ((TextView) words.getChildAt(1)).setText(r.minutes() + " min");
            return row;
        }
    };

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        store = new Store(this);
        LinearLayout page = Parts.still(this); // a ListView scrolls by itself
        Parts.title(page, "Recipes");
        search = Parts.field(page, "Search", "");
        search.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int a, int b, int c) {}
            @Override public void onTextChanged(CharSequence s, int a, int b, int c) {}
            @Override public void afterTextChanged(Editable s) { look(); }
        });
        LinearLayout tools = Parts.row(this, "", null, Ui.button(this, "Order", this::order), null);
        count = (TextView) ((LinearLayout) tools.getChildAt(0)).getChildAt(0);
        tools.addView(Parts.icon(this, R.drawable.ic_add, "Add a recipe", () -> edit(null)));
        Ui.add(page, tools, 8);
        ListView list = new ListView(this);
        list.setAdapter(rows);
        list.setDivider(new android.graphics.drawable.ColorDrawable(getColor(R.color.line)));
        list.setDividerHeight(1);
        list.setOnItemClickListener((l, v, i, id) -> edit(found.get(i)));
        Parts.fill(page, list);
        look();
    }

    private void look() {
        found = store.find(search.getText().toString(), quickest);
        count.setText(found.size() == 1 ? "1 recipe" : String.format("%,d recipes", found.size()));
        rows.notifyDataSetChanged();
    }

    private void order() {
        String[] names = {"By name", "Quickest first"};
        new AlertDialog.Builder(this).setTitle("Order").setSingleChoiceItems(names, quickest ? 1 : 0, (d, which) -> { quickest = which == 1; look(); d.dismiss(); }).show();
    }

    private void edit(Store.Recipe r) {
        LinearLayout form = new LinearLayout(this);
        form.setOrientation(LinearLayout.VERTICAL);
        int side = Ui.dp(this, 24);
        form.setPadding(side, 0, side, 0);
        EditText name = Parts.field(form, "Name", r == null ? "" : r.name()), minutes = Parts.number(form, "Minutes", r == null ? "" : "" + r.minutes(), false);
        var b = new AlertDialog.Builder(this).setTitle(r == null ? "Add a recipe" : "Change recipe").setView(form).setPositiveButton("Save", null).setNegativeButton("Cancel", null);
        if (r != null) b.setNeutralButton("Delete", (d, w) -> { store.drop(r.id()); look(); Parts.undo(this, r.name() + " deleted", () -> { store.put(r); look(); }); });
        AlertDialog d = b.show();
        // Set here, not above: a button set above closes the window even when something is missing.
        d.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> {
            String n = name.getText().toString().strip(), m = minutes.getText().toString();
            if (n.isEmpty()) { name.setError("Give it a name"); return; }
            if (!m.matches("\\d{1,4}")) { minutes.setError("How many minutes?"); return; }
            store.put(new Store.Recipe(r == null ? 0 : r.id(), n, Integer.parseInt(m)));
            d.dismiss();
            look();
        });
    }

    @Override protected void onDestroy() { store.close(); super.onDestroy(); }
}
// </part>
