package forge.app;

public class StepsTest {
    public static void main(String[] args) {
        assert MainActivity.today(5000, "b", "a", 1000, 900) == 0;
        assert MainActivity.today(5300, "b", "b", 5000, 0) == 300;
        assert MainActivity.today(40, "b", "b", 5000, 300) == 340; // started anew
    }
}
