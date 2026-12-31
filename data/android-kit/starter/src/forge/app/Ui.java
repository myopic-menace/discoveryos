package forge.app;

import android.app.Activity;
import android.content.Context;
import android.graphics.Insets;
import android.util.TypedValue;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/** The few parts every screen is made of. */
final class Ui {
    private Ui() {}

    static int dp(Context c, float n) {
        return Math.round(n * c.getResources().getDisplayMetrics().density);
    }

    /** A column that scrolls and stays clear of the camera, the status bar and the keyboard. */
    static LinearLayout page(Activity a) {
        LinearLayout column = new LinearLayout(a);
        column.setOrientation(LinearLayout.VERTICAL);
        int side = dp(a, 20);
        ScrollView scroll = new ScrollView(a);
        scroll.setFillViewport(true);
        scroll.addView(column);
        scroll.setOnApplyWindowInsetsListener((v, insets) -> {
            Insets i = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            column.setPadding(side + i.left, side + i.top, side + i.right, side + i.bottom);
            return WindowInsets.CONSUMED;
        });
        column.setPadding(side, side, side, side);
        a.setContentView(scroll);
        return column;
    }

    static TextView text(Context c, String words, float size) {
        TextView t = new TextView(c);
        t.setText(words);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
        t.setTextColor(color(c, android.R.attr.textColorPrimary));
        return t;
    }

    static Button button(Context c, String words, Runnable tapped) {
        Button b = new Button(c);
        b.setText(words);
        b.setAllCaps(false);
        b.setMinHeight(dp(c, 48));
        b.setOnClickListener(v -> tapped.run());
        return b;
    }

    /** Puts a view below the last one, as wide as the page. */
    static void add(LinearLayout column, View v, int gap) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        p.topMargin = dp(column.getContext(), gap);
        column.addView(v, p);
    }

    static int color(Context c, int attr) {
        TypedValue v = new TypedValue();
        // One of the app's own colors is fine too: R.color.accent.
        if (!c.getTheme().resolveAttribute(attr, v, true)) return c.getColor(attr);
        return v.resourceId != 0 ? c.getColor(v.resourceId) : v.data;
    }
}
