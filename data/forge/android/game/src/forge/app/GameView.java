package forge.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.Choreographer;
import android.view.MotionEvent;
import android.view.View;
import java.util.function.Consumer;

// <part>
/** Draws the world and moves it on, once for every picture the screen shows. */
final class GameView extends View implements Choreographer.FrameCallback {
    private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Consumer<World> ended;
    World world;
    private boolean runs;
    private long last;
    private float to = 50;

    GameView(Context c, Consumer<World> ended) { super(c); this.ended = ended; setContentDescription("The game"); }

    void play(World w) { world = w; to = w.x; go(); }

    void go() { if (runs || world == null || world.over) return; runs = true; last = 0; Choreographer.getInstance().postFrameCallback(this); }
    void stop() { runs = false; Choreographer.getInstance().removeFrameCallback(this); }

    @Override public void doFrame(long now) {
        if (!runs) return;
        if (last > 0) world.step(Math.min(.05f, (now - last) / 1e9f), to); // after a hiccup no big jump
        last = now;
        invalidate();
        if (world.over) { stop(); ended.accept(world); } else Choreographer.getInstance().postFrameCallback(this);
    }

    private float scale() { return Math.min(getWidth() / 100f, getHeight() / 150f); }

    @Override protected void onDraw(Canvas c) {
        float k = scale();
        c.translate((getWidth() - 100 * k) / 2, (getHeight() - 150 * k) / 2);
        c.scale(k, k);
        p.setColor(getContext().getColor(R.color.card));
        c.drawRoundRect(0, 0, 100, 150, 5, 5, p);
        if (world == null) return;
        c.clipRect(0, 0, 100, 150);
        p.setColor(getContext().getColor(R.color.soft));
        for (World.Rock r : world.rocks) c.drawCircle(r.x, r.y, r.r, p);
        p.setColor(getContext().getColor(R.color.mark));
        c.drawCircle(world.x, 138, 4, p);
        p.setTextSize(7);
        c.drawText((int) world.time + " s", 5, 11, p);
    }

    @Override public boolean onTouchEvent(MotionEvent e) {
        float k = scale();
        to = Math.max(4, Math.min(96, (e.getX() - (getWidth() - 100 * k) / 2) / k));
        return true;
    }
}
// </part>
