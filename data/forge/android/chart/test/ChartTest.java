package forge.app;

public class ChartTest {
    public static void main(String[] args) {
        assert Chart.roundUp(7600) == 10000 && Chart.roundUp(1200) == 2000 && Chart.roundUp(0) == 1 && Chart.roundUp(500) == 500;
    }
}
