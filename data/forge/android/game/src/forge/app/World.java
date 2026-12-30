package forge.app;

import java.util.ArrayList;
import java.util.List;
import java.util.Random;

// <part>
/** The rules, in made-up units: 100 wide, 150 high. No Android, so they can be tested. */
final class World {
    static final class Rock { float x, y, r; }

    final List<Rock> rocks = new ArrayList<>();
    private final Random chance;
    float x = 50, time, next;
    boolean over;

    World(long seed) { chance = new Random(seed); }

    /** Moves everything on by dt seconds. The player goes toward `to`. */
    void step(float dt, float to) {
        if (over) return;
        time += dt;
        x += Math.max(-90 * dt, Math.min(90 * dt, to - x));
        next -= dt;
        if (next <= 0) {
            Rock r = new Rock();
            r.x = 5 + chance.nextFloat() * 90; r.y = -5; r.r = 3 + chance.nextFloat() * 3;
            rocks.add(r);
            next = Math.max(.25f, .9f - time / 80);
        }
        for (Rock r : rocks) { r.y += (45 + time) * dt; over |= Math.hypot(r.x - x, r.y - 138) < r.r + 4; }
        rocks.removeIf(r -> r.y > 160);
    }
}
// </part>
