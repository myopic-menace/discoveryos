package app.discovery.shell;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.util.Base64;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.webkit.MimeTypeMap;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.Toast;

import org.json.JSONArray;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.OutputStream;

/**
 * One page, as an app. The page is in the app itself and is shown at an
 * address of its own, so what it keeps stays with it. Everything else (a
 * link to a website) opens in the phone's browser, never in here.
 */
public class Main extends Activity {
    static final String HOST = "app.local";
    static final String HOME = "https://" + HOST + "/index.html";
    private static final int PICK = 1, SAVE = 2;

    private WebView web;
    private FrameLayout root;
    private ValueCallback<Uri[]> picking;
    private byte[] saving;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        root = new FrameLayout(this);
        web = new WebView(this);
        root.addView(web, new FrameLayout.LayoutParams(-1, -1));
        setContentView(root);
        // Clear of the status bar, the navigation bar, the camera and the keyboard.
        root.setOnApplyWindowInsetsListener((v, in) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets i = in.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                v.setPadding(i.left, i.top, i.right, i.bottom);
                return WindowInsets.CONSUMED;
            }
            v.setPadding(in.getSystemWindowInsetLeft(), in.getSystemWindowInsetTop(), in.getSystemWindowInsetRight(), in.getSystemWindowInsetBottom());
            return in.consumeSystemWindowInsets();
        });
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setTextZoom(Math.round(100 * Math.min(getResources().getConfiguration().fontScale, 1.5f)));
        web.addJavascriptInterface(new Phone(), "Phone");
        web.setWebViewClient(new Pages());
        web.setWebChromeClient(new Asks());
        web.setDownloadListener((url, agent, disposition, type, length) -> download(url, type));
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, this::back);
        }
        if (state == null || web.restoreState(state) == null) {
            web.loadUrl(HOME);
        }
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        web.saveState(out);
    }

    @Override
    protected void onPause() {
        web.onPause();
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        web.onResume();
    }

    @Override
    protected void onDestroy() {
        root.removeAllViews();
        web.destroy();
        super.onDestroy();
    }

    @Override
    public void onConfigurationChanged(Configuration c) {
        super.onConfigurationChanged(c);
        web.getSettings().setTextZoom(Math.round(100 * Math.min(c.fontScale, 1.5f)));
        match();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        back();
    }

    private void back() {
        if (web.canGoBack()) {
            web.goBack();
        } else {
            moveTaskToBack(true);
        }
    }

    /** The bars around the page take its color, with icons that show on it. */
    private void match() {
        web.evaluateJavascript("(()=>{const c=e=>e?getComputedStyle(e).backgroundColor:'';const n=s=>!s||s==='transparent'||/, 0\\)$/.test(s);let b=c(document.body);if(n(b))b=c(document.documentElement);return n(b)?'rgb(255, 255, 255)':b})()", v -> {
            String[] p = v == null ? new String[0] : v.replaceAll("[^0-9.,]", "").split(",");
            if (p.length < 3) {
                return;
            }
            try {
                int color = Color.rgb((int) Float.parseFloat(p[0]), (int) Float.parseFloat(p[1]), (int) Float.parseFloat(p[2]));
                boolean pale = Color.luminance(color) > 0.4;
                root.setBackgroundColor(color);
                getWindow().getDecorView().setBackgroundColor(color);
                if (Build.VERSION.SDK_INT >= 30) {
                    int both = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                    getWindow().getInsetsController().setSystemBarsAppearance(pale ? both : 0, both);
                } else {
                    getWindow().setStatusBarColor(color);
                    getWindow().setNavigationBarColor(color);
                    root.setSystemUiVisibility(pale ? View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR : 0);
                }
            } catch (NumberFormatException e) {
                // A color written some other way: the bars stay as they are.
            }
        });
    }

    private class Pages extends WebViewClient {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest r) {
            Uri u = r.getUrl();
            if (!HOST.equals(u.getHost())) {
                return null;
            }
            String path = u.getPath() == null || u.getPath().length() < 2 ? "index.html" : u.getPath().substring(1);
            try {
                String ext = MimeTypeMap.getFileExtensionFromUrl(path);
                String type = ext.equals("js") ? "text/javascript" : MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
                return new WebResourceResponse(type == null ? "application/octet-stream" : type, "utf-8", getAssets().open(path));
            } catch (IOException e) {
                WebResourceResponse no = new WebResourceResponse("text/plain", "utf-8", new ByteArrayInputStream(new byte[0]));
                no.setStatusCodeAndReasonPhrase(404, "Not here");
                return no;
            }
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            Uri u = r.getUrl();
            if (HOST.equals(u.getHost())) {
                return false;
            }
            // Only what a person would tap: a website, an email, a phone number, a map.
            String s = u.getScheme() == null ? "" : u.getScheme();
            if (r.hasGesture() && (s.equals("https") || s.equals("http") || s.equals("mailto") || s.equals("tel") || s.equals("geo") || s.equals("sms"))) {
                open(new Intent(s.equals("tel") ? Intent.ACTION_DIAL : Intent.ACTION_VIEW, u));
            }
            return true;
        }

        @Override
        public void onPageFinished(WebView v, String url) {
            match();
        }
    }

    private class Asks extends WebChromeClient {
        @Override
        public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> done, FileChooserParams p) {
            if (picking != null) {
                picking.onReceiveValue(null);
            }
            picking = done;
            try {
                startActivityForResult(p.createIntent(), PICK);
                return true;
            } catch (ActivityNotFoundException e) {
                picking = null;
                return false;
            }
        }
    }

    private void open(Intent i) {
        try {
            startActivity(i);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, "No app here can open that.", Toast.LENGTH_SHORT).show();
        }
    }

    /** A page's own download (a link to something it made): read it, then ask where it goes. */
    private void download(String url, String type) {
        if (url.startsWith("blob:") || url.startsWith("data:")) {
            JSONArray a = new JSONArray().put(url).put(type == null ? "" : type);
            web.evaluateJavascript("((u,t)=>fetch(u).then(r=>r.blob()).then(b=>{const f=new FileReader();f.onload=()=>Phone.keepFile((document.querySelector('a[download][href=\"'+CSS.escape(u)+'\"]')||{}).download||'',b.type||t,String(f.result).split(',')[1]||'');f.readAsDataURL(b)}))(..." + a + ")", null);
        } else if (url.startsWith("https://") && !HOST.equals(Uri.parse(url).getHost())) {
            open(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        }
    }

    private void save(String name, String type, byte[] data) {
        saving = data;
        Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE);
        i.setType(type == null || type.isEmpty() ? "application/octet-stream" : type.split(";")[0]);
        i.putExtra(Intent.EXTRA_TITLE, name == null || name.isEmpty() ? "file" : name);
        try {
            startActivityForResult(i, SAVE);
        } catch (ActivityNotFoundException e) {
            saving = null;
        }
    }

    @Override
    protected void onActivityResult(int what, int result, Intent data) {
        super.onActivityResult(what, result, data);
        if (what == PICK && picking != null) {
            Uri[] got = WebChromeClient.FileChooserParams.parseResult(result, data);
            if (result == RESULT_OK && data != null && data.getClipData() != null) {
                got = new Uri[data.getClipData().getItemCount()];
                for (int i = 0; i < got.length; i++) {
                    got[i] = data.getClipData().getItemAt(i).getUri();
                }
            }
            picking.onReceiveValue(got);
            picking = null;
        } else if (what == SAVE) {
            byte[] b = saving;
            saving = null;
            if (result != RESULT_OK || data == null || data.getData() == null || b == null) {
                return;
            }
            try (OutputStream o = getContentResolver().openOutputStream(data.getData(), "wt")) {
                o.write(b);
                Toast.makeText(this, "Saved", Toast.LENGTH_SHORT).show();
            } catch (IOException | RuntimeException e) {
                Toast.makeText(this, "It couldn't be saved.", Toast.LENGTH_SHORT).show();
            }
        }
    }

    /** What the page can ask of the phone: window.Phone. */
    private class Phone {
        /** Notify at a time (milliseconds, as Date.now()), and every day after if daily. */
        @JavascriptInterface
        public void remind(String id, String title, String text, double at, boolean daily) {
            runOnUiThread(() -> {
                if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 3);
                }
                // Too small to be a date: meant as "this long from now".
                long when = at < 100_000_000_000L ? System.currentTimeMillis() + (long) at : (long) at;
                Reminders.set(Main.this, id, title, text, when, daily);
            });
        }

        @JavascriptInterface
        public void cancelReminder(String id) {
            Reminders.cancel(Main.this, id);
        }

        @JavascriptInterface
        public void vibrate(int ms) {
            Vibrator v = getSystemService(Vibrator.class);
            if (v != null && v.hasVibrator()) {
                v.vibrate(VibrationEffect.createOneShot(Math.max(1, Math.min(ms, 2000)), VibrationEffect.DEFAULT_AMPLITUDE));
            }
        }

        @JavascriptInterface
        public void share(String text) {
            Intent i = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text);
            runOnUiThread(() -> open(Intent.createChooser(i, null)));
        }

        @JavascriptInterface
        public void saveFile(String name, String text) {
            String ext = MimeTypeMap.getFileExtensionFromUrl(Uri.encode(name));
            String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
            runOnUiThread(() -> save(name, type, text.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
        }

        @JavascriptInterface
        public void keepFile(String name, String type, String base64) {
            byte[] b = Base64.decode(base64, Base64.DEFAULT);
            runOnUiThread(() -> save(name, type, b));
        }

        @JavascriptInterface
        public void keepScreenOn(boolean on) {
            runOnUiThread(() -> {
                if (on) {
                    getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                } else {
                    getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                }
            });
        }
    }
}
