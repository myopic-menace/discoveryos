package forge.app;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.view.WindowInsets;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.IOException;
import java.util.Map;

// <part>
/** The app is a web page in assets/, and Java gives it what only a phone can: window.Phone. */
public class MainActivity extends Activity {
    // A made-up address that never leaves the phone. Unlike file:// it lets the page use fetch and modules.
    private static final String HOME = "https://app.local/";
    private static final Map<String, String> KINDS = Map.of("html", "text/html", "js", "text/javascript", "css", "text/css", "json", "application/json", "svg", "image/svg+xml", "png", "image/png", "woff2", "font/woff2");
    private WebView web;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        web = new WebView(this);
        web.setBackgroundColor(0xFF04091A); // no white flash
        var s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        web.addJavascriptInterface(new Phone(), "Phone");
        web.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest r) {
                if (!r.getUrl().toString().startsWith(HOME)) return null;
                String name = r.getUrl().getPath().substring(1);
                if (name.isEmpty()) name = "index.html";
                try { return new WebResourceResponse(KINDS.getOrDefault(name.substring(name.lastIndexOf('.') + 1), "application/octet-stream"), "utf-8", getAssets().open(name)); }
                catch (IOException e) { return new WebResourceResponse("text/plain", "utf-8", 404, "Not found", Map.of(), null); }
            }
            /** Links to elsewhere open in the browser: another site must never get window.Phone. */
            @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                if (r.getUrl().toString().startsWith(HOME)) return false;
                try { startActivity(new Intent(Intent.ACTION_VIEW, r.getUrl())); } catch (android.content.ActivityNotFoundException e) { /* nothing can open it */ }
                return true;
            }
            @Override public void onPageFinished(WebView v, String url) { room(); }
        });
        setContentView(web);
        web.setOnApplyWindowInsetsListener((v, insets) -> { room(); return insets; });
        web.loadUrl(HOME);
        if (Build.VERSION.SDK_INT >= 33) getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, this::goBack);
    }

    /** Tells the page how much of it lies under the phone's bars, as --top and --bottom. */
    private void room() {
        WindowInsets w = web.getRootWindowInsets();
        if (w == null) return;
        Insets i = w.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
        float d = getResources().getDisplayMetrics().density;
        web.evaluateJavascript("document.documentElement.style.cssText+=';--top:" + i.top / d + "px;--bottom:" + i.bottom / d + "px'", null);
    }

    private void goBack() { web.evaluateJavascript("!!(window.onBack && window.onBack())", did -> { if (!"true".equals(did)) finish(); }); }
    @Override public void onBackPressed() { goBack(); }

    /** What the page may call. These run on another thread: anything on the screen needs runOnUiThread. */
    private final class Phone {
        @JavascriptInterface public String load(String name) { return getSharedPreferences("page", MODE_PRIVATE).getString(name, null); }
        @JavascriptInterface public void save(String name, String text) { getSharedPreferences("page", MODE_PRIVATE).edit().putString(name, text).apply(); }
        @JavascriptInterface public void buzz(int ms) { getSystemService(Vibrator.class).vibrate(VibrationEffect.createOneShot(Math.max(1, Math.min(ms, 1000)), VibrationEffect.DEFAULT_AMPLITUDE)); }
        @JavascriptInterface public void share(String text) { runOnUiThread(() -> startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), "Share"))); }
    }

    @Override protected void onDestroy() { web.destroy(); super.onDestroy(); }
}
// </part>
