package forge.app;

public class WorldTest {
    public static void main(String[] args) {
        World w = new World(1);
        for (int i = 0; i < 60_000 && !w.over; i++) w.step(.016f, 50);
        assert w.over : "standing still ends it at some time";
        float at = w.time;
        w.step(1, 50);
        assert w.time == at;
        World s = new World(1);
        s.step(.1f, 90);
        assert s.x > 50 && s.x < 60;
    }
}
