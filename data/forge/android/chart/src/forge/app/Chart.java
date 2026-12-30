package forge.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.MotionEvent;
import android.view.View;
import java.util.List;

// <part>
/** A line or bars with a scale and a goal. A finger on it says the value there. */
final class Chart extends View {
    record Point(String label, float value) {}

    private final List<Point> points;
    private final float goal;
    private final boolean bars;
    private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    private int touched = -1;

    Chart(Context c, List<Point> points, float goal, boolean bars) {
        super(c);
        this.points = points; this.goal = goal; this.bars = bars;
        p.setTypeface(c.getResources().getFont(R.font.jost));
        setMinimumHeight(Ui.dp(c, 220));
        StringBuilder all = new StringBuilder();
        for (Point x : points) all.append(x.label).append(": ").append(words(x.value)).append(". ");
        setContentDescription(all); // for those who can't see it
    }

    @Override protected void onMeasure(int w, int h) { setMeasuredDimension(MeasureSpec.getSize(w), getSuggestedMinimumHeight()); }

    /** The top of the scale: 1, 2 or 5 with zeros, at or above n. */
    static float roundUp(float n) {
        float ten = (float) Math.pow(10, Math.floor(Math.log10(Math.max(n, 1))));
        for (float k : new float[] {1, 2, 5, 10}) if (k * ten >= n) return k * ten;
        return n;
    }

    static String words(float v) { return v == Math.rint(v) ? String.format("%,d", (long) v) : String.format("%.1f", v); }

    private float x(int i) {
        float left = Ui.dp(getContext(), 54), right = getWidth() - Ui.dp(getContext(), 8);
        return bars || points.size() < 2 ? left + (right - left) * (i + .5f) / points.size() : left + (right - left) * i / (points.size() - 1);
    }

    @Override protected void onDraw(Canvas c) {
        if (points.isEmpty()) return;
        Context k = getContext();
        float top = Ui.dp(k, 24), bottom = getHeight() - Ui.dp(k, 24), most = goal, small = getResources().getDimension(R.dimen.small);
        for (Point q : points) most = Math.max(most, q.value);
        most = roundUp(most);
        p.setTextSize(small);
        for (int i = 0; i <= 2; i++) {
            float v = most * i / 2, y = bottom - (bottom - top) * i / 2;
            p.setColor(k.getColor(R.color.line)); p.setStrokeWidth(Ui.dp(k, 1));
            c.drawLine(x(0), y, getWidth(), y, p);
            p.setColor(k.getColor(R.color.soft)); p.setTextAlign(Paint.Align.RIGHT);
            c.drawText(words(v), Ui.dp(k, 46), y + small / 3, p);
        }
        p.setTextAlign(Paint.Align.CENTER);
        int each = (points.size() + 5) / 6;
        for (int i = points.size() - 1; i >= 0; i -= each) c.drawText(points.get(i).label, Math.min(x(i), getWidth() - p.measureText(points.get(i).label) / 2), getHeight() - Ui.dp(k, 4), p);
        if (goal > 0) { p.setColor(k.getColor(R.color.good)); p.setStrokeWidth(Ui.dp(k, 2)); float y = bottom - (bottom - top) * goal / most; c.drawLine(x(0), y, getWidth(), y, p); }
        p.setColor(k.getColor(R.color.mark));
        float wide = Math.min(Ui.dp(k, 26), (x(1) - x(0)) * .7f);
        Path line = new Path();
        for (int i = 0; i < points.size(); i++) {
            float y = bottom - (bottom - top) * points.get(i).value / most;
            if (bars) c.drawRoundRect(x(i) - wide / 2, y, x(i) + wide / 2, bottom, Ui.dp(k, 4), Ui.dp(k, 4), p);
            else { c.drawCircle(x(i), y, Ui.dp(k, 4), p); if (i == 0) line.moveTo(x(i), y); else line.lineTo(x(i), y); }
        }
        if (!bars) { p.setStyle(Paint.Style.STROKE); p.setStrokeWidth(Ui.dp(k, 2.5f)); c.drawPath(line, p); p.setStyle(Paint.Style.FILL); }
        if (touched >= 0) {
            String s = points.get(touched).label + ": " + words(points.get(touched).value);
            p.setColor(k.getColor(R.color.ink));
            float half = p.measureText(s) / 2;
            c.drawText(s, Math.max(half, Math.min(getWidth() - half, x(touched))), small, p);
        }
    }

    @Override public boolean onTouchEvent(MotionEvent e) {
        if (points.isEmpty()) return false;
        if (e.getAction() == MotionEvent.ACTION_DOWN) getParent().requestDisallowInterceptTouchEvent(true);
        int best = 0;
        for (int i = 1; i < points.size(); i++) if (Math.abs(x(i) - e.getX()) < Math.abs(x(best) - e.getX())) best = i;
        touched = best;
        invalidate();
        return true;
    }
}
// </part>
