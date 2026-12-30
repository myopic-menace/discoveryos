package app.discovery.shell;

import android.annotation.SuppressLint;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.DisplayMetrics;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

/**
 * The page, wherever it runs: on the screen in Main, or unseen for a moment
 * when a widget's button is pressed. The page is in the app itself and is
 * shown at an address of its own, so what it keeps stays with it.
 */
final class Page {
    static final String HOST = "app.local";
    static final String HOME = "https://" + HOST + "/index.html";
    static final Handler UI = new Handler(Looper.getMainLooper());
    /** The one on the screen (or behind other apps), and the one nobody sees. */
    static Page shown, unseen;

    final Context c;
    final Main on;
    final WebView web;
    /** Only the page itself knows it: a website put into the page can't use the phone. */
    final String key = UUID.randomUUID().toString();
    private boolean ready;
    private final List<String> early = new ArrayList<>();
    private final List<Runnable> pressed = new ArrayList<>();

    @SuppressLint("SetJavaScriptEnabled")
    Page(Context c, Main on) {
        this.c = c;
        this.on = on;
        web = new WebView(c);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        web.addJavascriptInterface(new Shell(), "PhoneShell");
        web.setWebViewClient(new Client());
    }

    /** Tell the page something the phone says by itself. */
    void tell(String what, Object value) {
        run("window.__phone&&__phone(0," + JSONObject.quote(what) + "," + Calls.json(value) + ")");
    }

    void answer(int id, boolean ok, Object value) {
        if (id != 0) {
            run("window.__phone&&__phone(" + id + "," + ok + "," + Calls.json(value) + ")");
        }
    }

    private void run(String js) {
        UI.post(() -> {
            if (ready) {
                web.evaluateJavascript(js, null);
            } else {
                early.add(js);
            }
        });
    }

    void gone() {
        ready = false;
        early.clear();
        done();
        web.destroy();
    }

    private void done() {
        List<Runnable> all = new ArrayList<>(pressed);
        pressed.clear();
        for (Runnable r : all) {
            r.run();
        }
    }

    /** The page has done what a widget button asked. */
    void pressed() {
        if (!pressed.isEmpty()) {
            pressed.remove(0).run();
        }
    }

    /**
     * A widget button, or (with an empty id) time to fill the widget in again.
     * With no page about, one is opened unseen and closed when it is done.
     */
    static void press(Context c, String id, Runnable after) {
        boolean[] over = {false};
        Runnable once = () -> {
            if (!over[0]) {
                over[0] = true;
                after.run();
            }
        };
        if (shown != null) {
            shown.pressed.add(once);
            shown.tell("press", id);
            UI.postDelayed(once, 5000);
            return;
        }
        if (unseen == null) {
            unseen = new Page(c.getApplicationContext(), null);
            DisplayMetrics d = c.getResources().getDisplayMetrics();
            unseen.web.measure(View.MeasureSpec.makeMeasureSpec(d.widthPixels, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(d.heightPixels, View.MeasureSpec.EXACTLY));
            unseen.web.layout(0, 0, d.widthPixels, d.heightPixels);
            unseen.web.loadUrl(HOME);
        }
        Page p = unseen;
        Runnable close = () -> UI.postDelayed(() -> {
            if (unseen == p && p.pressed.isEmpty()) {
                unseen = null;
                p.gone();
                // What the page kept is written as it closes.
                UI.postDelayed(once, 700);
            } else {
                once.run();
            }
        }, 200);
        p.pressed.add(close);
        p.tell("press", id);
        UI.postDelayed(() -> {
            if (!over[0] && unseen == p) {
                unseen = null;
                p.gone();
            }
            once.run();
        }, 8500);
    }

    private class Shell {
        @JavascriptInterface
        public void call(String k, int id, String name, String args) {
            if (!key.equals(k)) {
                return;
            }
            try {
                JSONArray a = new JSONArray(args);
                UI.post(() -> Calls.run(Page.this, id, name, a));
            } catch (JSONException e) {
                answer(id, false, "The phone could not read that.");
            }
        }
    }

    private class Client extends WebViewClient {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest r) {
            return HOST.equals(r.getUrl().getHost()) ? Serve.answer(c, key, r) : null;
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            Uri u = r.getUrl();
            if (HOST.equals(u.getHost())) {
                return false;
            }
            // A website shown in a frame of the page stays there.
            if (!r.isForMainFrame()) {
                return false;
            }
            // Only what a person would tap: a website, an email, a phone number, a map.
            String s = u.getScheme() == null ? "" : u.getScheme();
            if (on != null && r.hasGesture() && (s.equals("https") || s.equals("http") || s.equals("mailto") || s.equals("tel") || s.equals("geo") || s.equals("sms"))) {
                on.open(new Intent(s.equals("tel") ? Intent.ACTION_DIAL : Intent.ACTION_VIEW, u));
            }
            return true;
        }

        @Override
        public void onPageStarted(WebView v, String url, android.graphics.Bitmap icon) {
            ready = false;
        }

        @Override
        public void onPageFinished(WebView v, String url) {
            ready = true;
            for (String js : early) {
                web.evaluateJavascript(js, null);
            }
            early.clear();
            if (on != null) {
                on.match();
            }
        }
    }
}
