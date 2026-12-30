package forge.app;

import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONException;
import org.json.JSONObject;

// <part>
/** Gets a page from the internet and reads it. No Android in here, so it can be tested. */
final class Weather {
    record Day(String day, double high, double low) {}

    /** Slow: never on the screen's thread. */
    static String get(String address) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(address).openConnection();
        c.setConnectTimeout(10_000);
        c.setReadTimeout(15_000);
        try {
            if (c.getResponseCode() != 200) throw new IOException("the site answered " + c.getResponseCode());
            try (InputStream i = c.getInputStream()) { return new String(i.readAllBytes(), "UTF-8"); }
        } finally { c.disconnect(); }
    }

    static List<Day> read(String json) throws JSONException {
        JSONObject d = new JSONObject(json).getJSONObject("daily");
        List<Day> l = new ArrayList<>();
        for (int i = 0; i < d.getJSONArray("time").length(); i++)
            l.add(new Day(d.getJSONArray("time").getString(i), d.getJSONArray("temperature_2m_max").getDouble(i), d.getJSONArray("temperature_2m_min").getDouble(i)));
        return l;
    }
}
// </part>
