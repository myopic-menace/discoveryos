package forge.app;

public class WeatherTest {
    public static void main(String[] args) throws Exception {
        var l = Weather.read("{\"daily\":{\"time\":[\"2026-12-30\",\"2026-12-31\"],\"temperature_2m_max\":[41.2,38],\"temperature_2m_min\":[20,18.5]}}");
        assert l.size() == 2 && l.get(1).low() == 18.5 && l.get(0).day().equals("2026-12-30");
        try { Weather.read("<html>"); assert false; } catch (org.json.JSONException e) { /* right */ }
    }
}
