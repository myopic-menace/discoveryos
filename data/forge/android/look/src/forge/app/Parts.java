package forge.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Insets;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import java.util.function.Consumer;
import java.util.function.IntConsumer;

/** More parts for screens, beside those in Ui, in the look of Duskfall. */
final class Parts {
    private Parts() {}

    /** The name of the page, at its top. */
    static TextView title(LinearLayout page, String words) {
        TextView t = Ui.text(page.getContext(), words.toUpperCase(), 22);
        t.setLetterSpacing(.16f);
        t.setAccessibilityHeading(true);
        Ui.add(page, t, 0);
        return t;
    }

    /** A card on the page, to put things in with Ui.add. The heading may be null. */
    static LinearLayout card(LinearLayout page, String heading) {
        Context c = page.getContext();
        LinearLayout card = new LinearLayout(c);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackgroundResource(R.drawable.card);
        int pad = Ui.dp(c, 18);
        card.setPadding(pad, pad, pad, pad);
        if (heading != null) {
            TextView t = Ui.text(c, heading.toUpperCase(), 13);
            t.setLetterSpacing(.16f);
            t.setTypeface(c.getResources().getFont(R.font.jost_medium));
            t.setTextColor(c.getColor(R.color.heading));
            card.addView(t);
        }
        Ui.add(page, card, 16);
        return card;
    }

    /** One row: a title, a line under it, something at the right. detail, right and tapped may be null. */
    static LinearLayout row(Context c, String title, String detail, View right, Runnable tapped) {
        LinearLayout row = new LinearLayout(c), words = new LinearLayout(c);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(Ui.dp(c, 56));
        words.setOrientation(LinearLayout.VERTICAL);
        words.addView(Ui.text(c, title, 16));
        if (detail != null) words.addView(soft(c, detail));
        row.addView(words, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        if (right != null) row.addView(right);
        if (tapped != null) row.setOnClickListener(v -> tapped.run());
        return row;
    }

    /** Quiet, small words. */
    static TextView soft(Context c, String words) {
        TextView t = Ui.text(c, words, 14);
        t.setTextColor(c.getColor(R.color.soft));
        return t;
    }

    /** The one bright button of a page: Parts.main(Ui.button(...)). */
    static Button main(Button b) {
        b.setBackgroundResource(R.drawable.main);
        b.setTextColor(b.getContext().getColor(R.color.on));
        return b;
    }

    /** Round button with only a picture; `says` is what it does, in words. */
    static View icon(Context c, int picture, String says, Runnable tapped) {
        var v = new android.widget.ImageButton(c);
        v.setImageResource(picture);
        v.setImageTintList(ColorStateList.valueOf(c.getColor(R.color.ink)));
        v.setBackgroundResource(R.drawable.button);
        v.setContentDescription(says);
        v.setOnClickListener(x -> tapped.run());
        int size = Ui.dp(c, 48);
        var p = new LinearLayout.LayoutParams(size, size);
        p.setMarginStart(Ui.dp(c, 8));
        v.setLayoutParams(p);
        return v;
    }

    /** A box to write in, with its label above it. */
    static EditText field(LinearLayout page, String label, String value) {
        Context c = page.getContext();
        EditText f = new EditText(c);
        f.setId(View.generateViewId());
        f.setSingleLine(true);
        f.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        f.setText(value);
        TextView t = soft(c, label);
        t.setLabelFor(f.getId());
        Ui.add(page, t, 14);
        Ui.add(page, f, 4);
        return f;
    }

    /** A box for a number, with a dot when `dot` is true. */
    static EditText number(LinearLayout page, String label, String value, boolean dot) {
        EditText f = field(page, label, value);
        f.setInputType(InputType.TYPE_CLASS_NUMBER | (dot ? InputType.TYPE_NUMBER_FLAG_DECIMAL : 0));
        return f;
    }

    /** A row with a switch. The whole row can be pressed. */
    static Switch toggle(LinearLayout card, String words, String detail, boolean on, Consumer<Boolean> changed) {
        Context c = card.getContext();
        Switch s = new Switch(c);
        s.setChecked(on);
        s.setMinimumHeight(Ui.dp(c, 48));
        s.setContentDescription(words);
        s.setOnCheckedChangeListener((v, now) -> changed.accept(now));
        Ui.add(card, row(c, words, detail, s, s::toggle), 4);
        return s;
    }

    /** Asks before something can't be undone. */
    static void ask(Activity a, String question, String yes, Runnable then) {
        new AlertDialog.Builder(a).setTitle(question).setPositiveButton(yes, (d, w) -> then.run()).setNegativeButton("Cancel", null).show();
    }

    /** "Milk deleted  Undo" at the bottom of the screen for seven seconds. */
    static void undo(Activity a, String words, Runnable back) {
        FrameLayout all = a.findViewById(android.R.id.content);
        View old = all.findViewWithTag("undo");
        if (old != null) all.removeView(old);
        Button b = Ui.button(a, "Undo", null);
        LinearLayout bar = row(a, words, null, b, null);
        b.setOnClickListener(v -> { all.removeView(bar); back.run(); });
        bar.setTag("undo");
        bar.setBackgroundResource(R.drawable.card);
        bar.setPadding(Ui.dp(a, 18), Ui.dp(a, 6), Ui.dp(a, 6), Ui.dp(a, 6));
        bar.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        var p = new FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM);
        WindowInsets i = all.getRootWindowInsets();
        int side = Ui.dp(a, 16), under = i == null ? 0 : i.getInsets(WindowInsets.Type.systemBars()).bottom;
        p.setMargins(side, 0, side, side + under);
        all.addView(bar, p);
        bar.postDelayed(() -> all.removeView(bar), 7000);
    }

    /** A page that doesn't scroll by itself: for a ListView, a canvas or a web page, added with fill(). */
    static LinearLayout still(Activity a) {
        LinearLayout column = new LinearLayout(a);
        column.setOrientation(LinearLayout.VERTICAL);
        int side = Ui.dp(a, 20);
        column.setPadding(side, side, side, 0);
        column.setOnApplyWindowInsetsListener((v, insets) -> {
            Insets i = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(side + i.left, side + i.top, side + i.right, i.bottom);
            return WindowInsets.CONSUMED;
        });
        a.setContentView(column);
        return column;
    }

    /** Puts a view on a still page so that it takes all the room that is left. */
    static void fill(LinearLayout page, View v) {
        var p = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1);
        p.topMargin = Ui.dp(page.getContext(), 12);
        page.addView(v, p);
    }

    /** A page with a bar of 2 to 5 pages under it. Draw the page again when `go` says another was pressed. */
    static LinearLayout tabs(Activity a, String[] names, int[] icons, int open, IntConsumer go) {
        LinearLayout all = new LinearLayout(a), column = new LinearLayout(a), bar = new LinearLayout(a);
        all.setOrientation(LinearLayout.VERTICAL);
        column.setOrientation(LinearLayout.VERTICAL);
        ScrollView scroll = new ScrollView(a);
        scroll.setFillViewport(true);
        scroll.addView(column);
        for (int i = 0; i < names.length; i++) {
            int n = i;
            TextView t = Ui.text(a, names[i], 13);
            int color = a.getColor(i == open ? R.color.mark : R.color.soft);
            t.setTextColor(color);
            t.setGravity(Gravity.CENTER);
            t.setMaxLines(1);
            t.setMinHeight(Ui.dp(a, 60));
            t.setPadding(0, Ui.dp(a, 8), 0, Ui.dp(a, 6));
            t.setCompoundDrawablesWithIntrinsicBounds(0, icons[i], 0, 0);
            t.setCompoundDrawableTintList(ColorStateList.valueOf(color));
            t.setSelected(i == open);
            t.setOnClickListener(v -> { if (n != open) go.accept(n); });
            bar.addView(t, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        }
        bar.setBackgroundColor(a.getColor(R.color.card));
        all.addView(scroll, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1));
        all.addView(bar);
        int side = Ui.dp(a, 20);
        all.setOnApplyWindowInsetsListener((v, insets) -> {
            Insets i = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()), keys = insets.getInsets(WindowInsets.Type.ime());
            column.setPadding(side + i.left, side + i.top, side + i.right, side);
            bar.setPadding(i.left, 0, i.right, i.bottom);
            bar.setVisibility(keys.bottom > 0 ? View.GONE : View.VISIBLE);
            all.setPadding(0, 0, 0, keys.bottom);
            return WindowInsets.CONSUMED;
        });
        column.setPadding(side, side, side, side);
        a.setContentView(all);
        return column;
    }
}
