package app.discovery.shell;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.role.RoleManager;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.GeolocationPermissions;
import android.webkit.PermissionRequest;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebView;
import android.widget.FrameLayout;
import android.widget.Toast;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

/**
 * One page, as an app. Everything else (a link to a website) opens in the
 * phone's browser, never in here.
 */
public class Main extends Activity {
    Page page;
    private WebView web;
    private FrameLayout root;
    private boolean front;
    private int asked = 10;
    private final Map<Integer, BiConsumer<Integer, Intent>> results = new HashMap<>();
    private final Map<Integer, Runnable> permits = new HashMap<>();

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (Page.unseen != null) {
            Page p = Page.unseen;
            Page.unseen = null;
            p.gone();
        }
        root = new FrameLayout(this);
        page = new Page(this, this);
        Page.shown = page;
        web = page.web;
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
        web.getSettings().setTextZoom(Math.round(100 * Math.min(getResources().getConfiguration().fontScale, 1.5f)));
        web.setWebChromeClient(new Asks());
        web.setDownloadListener((url, agent, disposition, type, length) -> download(url));
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, this::back);
        }
        if (state == null || web.restoreState(state) == null) {
            web.loadUrl(Page.HOME);
        }
        pressed(getIntent());
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        if (i.hasCategory(Intent.CATEGORY_HOME)) {
            page.tell("home", front);
        }
        pressed(i);
    }

    /**
     * Opened by a widget button that opens the app, or by Health Connect asking
     * why. The button's own door (Press) is shut to other apps, so none of them
     * can press it.
     */
    private void pressed(Intent i) {
        String id = i.getStringExtra("press");
        if (id != null && i.getComponent() != null && i.getComponent().getClassName().equals("app.discovery.shell.Press")) {
            i.removeExtra("press");
            page.tell("press", id);
        }
        if ("android.intent.action.VIEW_PERMISSION_USAGE".equals(i.getAction())) {
            i.setAction(Intent.ACTION_MAIN);
            boolean online = checkSelfPermission(android.Manifest.permission.INTERNET) == PackageManager.PERMISSION_GRANTED;
            new AlertDialog.Builder(this).setMessage("This app shows your health data on its own pages. " + (online ? "It can also use the internet." : "It can't use the internet, so nothing it reads leaves this phone.")).setPositiveButton(android.R.string.ok, null).show();
        }
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        web.saveState(out);
    }

    @Override
    protected void onPause() {
        front = false;
        web.onPause();
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        front = true;
        web.onResume();
        Music.show();
    }

    boolean front() {
        return front;
    }

    @Override
    protected void onDestroy() {
        if (Page.shown == page) {
            Page.shown = null;
        }
        Apps.forget(this);
        root.removeAllViews();
        page.gone();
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
        } else if (!Apps.isHome(this)) {
            moveTaskToBack(true);
        }
    }

    /** The bars around the page take its color, with icons that show on it. */
    void match() {
        web.evaluateJavascript("(()=>{const c=e=>e?getComputedStyle(e).backgroundColor:'';const n=s=>!s||s==='transparent'||/, 0\\)$/.test(s);let b=c(document.body);if(n(b))b=c(document.documentElement);return n(b)?'none':b})()", v -> {
            if (v != null && v.contains("none")) {
                if (Apps.canBeHome(this)) {
                    // A home screen with no background of its own shows the wallpaper.
                    getWindow().setFormat(PixelFormat.TRANSLUCENT);
                    getWindow().addFlags(WindowManager.LayoutParams.FLAG_SHOW_WALLPAPER);
                    getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Color.TRANSPARENT));
                    root.setBackgroundColor(Color.TRANSPARENT);
                    web.setBackgroundColor(Color.TRANSPARENT);
                    bars(Color.TRANSPARENT, false);
                    return;
                }
                v = "rgb(255, 255, 255)";
            }
            String[] p = v == null ? new String[0] : v.replaceAll("[^0-9.,]", "").split(",");
            if (p.length < 3) {
                return;
            }
            try {
                int color = Color.rgb((int) Float.parseFloat(p[0]), (int) Float.parseFloat(p[1]), (int) Float.parseFloat(p[2]));
                root.setBackgroundColor(color);
                getWindow().getDecorView().setBackgroundColor(color);
                bars(color, Color.luminance(color) > 0.4);
            } catch (NumberFormatException e) {
                // A color written some other way: the bars stay as they are.
            }
        });
    }

    private void bars(int color, boolean pale) {
        if (Build.VERSION.SDK_INT >= 30) {
            int both = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            getWindow().getInsetsController().setSystemBarsAppearance(pale ? both : 0, both);
        } else {
            root.setSystemUiVisibility(pale ? View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR : 0);
        }
        if (Build.VERSION.SDK_INT < 35) {
            getWindow().setStatusBarColor(color);
            getWindow().setNavigationBarColor(color);
        }
    }

    // ---------------------------------------------------------------- asking the person

    /** Another screen (a camera, a list of files), and what comes back from it. */
    void ask(Intent i, BiConsumer<Integer, Intent> then) throws ActivityNotFoundException {
        int n = ++asked;
        startActivityForResult(i, n);
        results.put(n, then);
    }

    @Override
    protected void onActivityResult(int what, int result, Intent data) {
        super.onActivityResult(what, result, data);
        BiConsumer<Integer, Intent> then = results.remove(what);
        if (then != null) {
            then.accept(result, data);
        }
    }

    /** Permissions, asked for the first time they are needed. */
    void permit(List<String> names, Consumer<Boolean> then) {
        List<String> missing = new ArrayList<>();
        for (String s : names) {
            if (checkSelfPermission(s) != PackageManager.PERMISSION_GRANTED) {
                missing.add(s);
            }
        }
        if (missing.isEmpty()) {
            then.accept(true);
            return;
        }
        // The answer to two questions at once comes back as a no: one after the other.
        if (!permits.isEmpty()) {
            Page.UI.postDelayed(() -> {
                if (!isDestroyed()) {
                    permit(names, then);
                }
            }, 400);
            return;
        }
        int n = ++asked;
        permits.put(n, () -> then.accept(checkSelfPermission(names.get(0)) == PackageManager.PERMISSION_GRANTED));
        requestPermissions(missing.toArray(new String[0]), n);
    }

    @Override
    public void onRequestPermissionsResult(int what, String[] names, int[] got) {
        super.onRequestPermissionsResult(what, names, got);
        Runnable then = permits.remove(what);
        if (then != null) {
            then.run();
        }
    }

    boolean declares(String permission) {
        try {
            String[] all = getPackageManager().getPackageInfo(getPackageName(), PackageManager.GET_PERMISSIONS).requestedPermissions;
            return all != null && java.util.Arrays.asList(all).contains(permission);
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        }
    }

    /** Ask to be the phone's home screen. */
    void becomeHome(Runnable then) {
        if (Build.VERSION.SDK_INT >= 29) {
            RoleManager roles = getSystemService(RoleManager.class);
            if (roles.isRoleAvailable(RoleManager.ROLE_HOME) && !roles.isRoleHeld(RoleManager.ROLE_HOME)) {
                ask(roles.createRequestRoleIntent(RoleManager.ROLE_HOME), (r, d) -> then.run());
                return;
            }
        }
        ask(new Intent(android.provider.Settings.ACTION_HOME_SETTINGS), (r, d) -> then.run());
    }

    private class Asks extends WebChromeClient {
        @Override
        public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> done, FileChooserParams p) {
            try {
                ask(p.createIntent(), (result, data) -> {
                    Uri[] got = FileChooserParams.parseResult(result, data);
                    if (result == RESULT_OK && data != null && data.getClipData() != null) {
                        got = new Uri[data.getClipData().getItemCount()];
                        for (int i = 0; i < got.length; i++) {
                            got[i] = data.getClipData().getItemAt(i).getUri();
                        }
                    }
                    done.onReceiveValue(got);
                });
                return true;
            } catch (ActivityNotFoundException e) {
                return false;
            }
        }

        /** The page's own live camera or microphone, never a website's. */
        @Override
        public void onPermissionRequest(PermissionRequest r) {
            if (!Page.HOST.equals(r.getOrigin().getHost())) {
                r.deny();
                return;
            }
            List<String> need = new ArrayList<>();
            for (String s : r.getResources()) {
                if (s.equals(PermissionRequest.RESOURCE_VIDEO_CAPTURE)) {
                    need.add(android.Manifest.permission.CAMERA);
                } else if (s.equals(PermissionRequest.RESOURCE_AUDIO_CAPTURE)) {
                    need.add(android.Manifest.permission.RECORD_AUDIO);
                } else {
                    r.deny();
                    return;
                }
            }
            permit(need, ok -> {
                boolean all = ok;
                for (String s : need) {
                    all &= checkSelfPermission(s) == PackageManager.PERMISSION_GRANTED;
                }
                if (all) {
                    r.grant(r.getResources());
                } else {
                    r.deny();
                }
            });
        }

        @Override
        public void onGeolocationPermissionsShowPrompt(String origin, GeolocationPermissions.Callback done) {
            if (!Page.HOST.equals(Uri.parse(origin).getHost())) {
                done.invoke(origin, false, false);
                return;
            }
            // About where is enough: a person may allow only that.
            permit(List.of(android.Manifest.permission.ACCESS_COARSE_LOCATION, android.Manifest.permission.ACCESS_FINE_LOCATION), ok -> done.invoke(origin, ok, false));
        }
    }

    void open(Intent i) {
        try {
            startActivity(i);
        } catch (ActivityNotFoundException | SecurityException e) {
            say("No app here can open that.");
        }
    }

    void say(String text) {
        Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
    }

    /** A page's own download (a link to something it made): the page reads it, then asks where it goes. */
    private void download(String url) {
        if (url.startsWith("blob:") || url.startsWith("data:")) {
            try {
                page.tell("download", new JSONObject().put("url", url));
            } catch (JSONException e) {
                // A plain address can't fail to be written.
            }
        } else if (url.startsWith("https://") && !Page.HOST.equals(Uri.parse(url).getHost())) {
            open(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        }
    }
}
