package io.github.tyraeldiablo.spypaper;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Message;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup.LayoutParams;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Spypaper'ı Termux'ta başlatır ve panelini gösterir. Panelin kendisi tarayıcıda açılanla aynıdır. */
public final class Main extends Activity {
    private static final String PANEL = "http://127.0.0.1:8767/";
    private static final String TERMUX_PAGE = "https://f-droid.org/packages/com.termux/";
    private static final Pattern KEY = Pattern.compile("#k=[A-Z0-9-]+");
    private static final int PICK = 1, SAVE = 2;
    /** Programın açılması için (saniye). */
    private static final int LIMIT = 60;

    /** Ekrandaki pencere; `Done` sonucu buna verir. */
    static Main open;

    private enum At { ASK, STARTING, PANEL, STOPPED }

    private At at = At.ASK;
    /** Her başlatma denemesi artırır; eski denemenin beklemesi biter. */
    private volatile int turn;
    private WebView web;
    private View cover;
    private TextView title, text, code, more;
    private ProgressBar busy;
    private Button first, second;
    private ValueCallback<Uri[]> picking;
    private String saving;

    @Override
    protected void onCreate(Bundle old) {
        super.onCreate(old);
        open = this;
        web = browser();
        cover = cover();
        FrameLayout all = new FrameLayout(this);
        all.addView(web);
        all.addView(cover);
        setContentView(all);
    }

    @Override
    protected void onDestroy() {
        turn++;
        if (open == this) {
            open = null;
        }
        web.destroy();
        super.onDestroy();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (at == At.ASK) { // izin penceresinden ya da Termux'tan dönüldü
            next();
        } else if (at == At.PANEL) {
            check();
        }
    }

    // ------------------------------------------------------------------ adımlar
    private void next() {
        if (!Termux.installed(this)) {
            ask(R.string.install_title, R.string.install_text, R.string.install_button, () -> link(Uri.parse(TERMUX_PAGE)));
        } else if (!Termux.allowed(this)) {
            ask(R.string.allow_title, R.string.allow_text, R.string.allow_button, this::permissions);
        } else {
            start();
        }
    }

    private void permissions() {
        String[] all = Build.VERSION.SDK_INT >= 33
                ? new String[] {Termux.PERMISSION, Manifest.permission.POST_NOTIFICATIONS}
                : new String[] {Termux.PERMISSION};
        requestPermissions(all, 0);
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] names, int[] results) {
        for (int i = 0; i < names.length; i++) {
            boolean no = names[i].equals(Termux.PERMISSION) && results[i] != PackageManager.PERMISSION_GRANTED;
            if (no && !shouldShowRequestPermissionRationale(Termux.PERMISSION)) {
                settings(getPackageName()); // Android artık sormuyor: izin yalnızca ayarlardan verilir
            }
        }
    }

    private void setup() {
        ask(R.string.setup_title, R.string.setup_text, R.string.setup_button, () -> {
            getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Termux", Termux.SETUP));
            Intent i = getPackageManager().getLaunchIntentForPackage(Termux.APP);
            if (i != null) {
                startActivity(i);
            }
        });
        code.setText(Termux.SETUP);
        code.setVisibility(View.VISIBLE);
        more.setText(R.string.battery_text);
        more.setVisibility(View.VISIBLE);
        second.setText(R.string.battery_button);
        second.setOnClickListener(v -> settings(Termux.APP));
        second.setVisibility(View.VISIBLE);
    }

    private void start() {
        int me = ++turn;
        at = At.STARTING;
        show(R.string.starting, 0);
        busy.setVisibility(View.VISIBLE);
        new Thread(() -> {
            boolean up = alive();
            if (!up) {
                try {
                    Termux.serve(this);
                } catch (RuntimeException e) {
                    later(me, () -> failed(String.valueOf(e.getMessage())));
                    return;
                }
            }
            for (int i = 0; !up && i < LIMIT * 2 && turn == me; i++) {
                sleep();
                up = alive();
            }
            boolean ok = up, known = up && known();
            later(me, () -> {
                if (!ok) {
                    failed("");
                } else if (known) {
                    panel("");
                } else {
                    Termux.code(this);
                }
            });
        }).start();
    }

    /** Termux'taki komut bitti. */
    void result(String kind, Bundle r) {
        String out = r.getString("stdout", ""), log = r.getString("stderr", "").trim(), why = r.getString("errmsg", "");
        boolean refused = r.getInt("err", RESULT_OK) != RESULT_OK; // komut hiç çalışmadı: Termux hazırlanmamış
        if (kind.equals(Termux.CODE)) {
            if (at == At.STARTING) {
                Matcher m = KEY.matcher(out);
                panel(m.find() ? m.group() : ""); // kod yoksa panel kendisi sorar
            }
        } else if (kind.equals(Termux.SERVE)) {
            turn++;
            int exit = r.getInt("exitCode", 0);
            if (at == At.STARTING && (refused || exit == Termux.NO_JAVA)) {
                setup();
            } else if (at == At.STARTING) {
                failed(log.isEmpty() ? why : log);
            } else {
                stopped(exit == 0 ? "" : log);
            }
        }
    }

    private void panel(String key) {
        at = At.PANEL;
        web.loadUrl(PANEL + key);
        cover.setVisibility(View.GONE);
        Done.running(this);
    }

    private void failed(String log) {
        at = At.STOPPED;
        show(R.string.failed, 0);
        log(log);
        button(first, R.string.retry, this::start);
    }

    private void stopped(String log) {
        at = At.STOPPED;
        web.loadUrl("about:blank");
        show(R.string.stopped, 0);
        log(log);
        button(first, R.string.start, this::start);
    }

    /** Arka plandayken program kapanmış olabilir (Android kapattıysa Termux sonuç da göndermez). */
    private void check() {
        int me = turn;
        new Thread(() -> {
            boolean up = alive();
            for (int i = 0; !up && i < 4; i++) {
                sleep();
                up = alive();
            }
            if (!up) {
                later(me, () -> {
                    if (at == At.PANEL) {
                        stopped("");
                    }
                });
            }
        }).start();
    }

    private void later(int me, Runnable what) {
        runOnUiThread(() -> {
            if (turn == me && !isDestroyed()) {
                what.run();
            }
        });
    }

    private static void sleep() {
        try {
            Thread.sleep(500);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    // ------------------------------------------------------------------ panelle konuşma
    private static boolean alive() {
        try {
            HttpURLConnection c = connect("");
            try (InputStream in = c.getInputStream()) {
                byte[] b = new byte[2048];
                int n = 0;
                for (int k; n < b.length && (k = in.read(b, n, b.length - n)) > 0; ) {
                    n += k;
                }
                return c.getResponseCode() == 200 && new String(b, 0, n, StandardCharsets.UTF_8).contains("<title>Spypaper");
            }
        } catch (IOException e) {
            return false;
        }
    }

    /** Bu pencerenin oturumu hâlâ geçerli mi? */
    private static boolean known() {
        String cookie = CookieManager.getInstance().getCookie(PANEL);
        if (cookie == null) {
            return false;
        }
        try {
            HttpURLConnection c = connect("api/ping");
            c.setRequestMethod("POST");
            c.setRequestProperty("Cookie", cookie);
            c.setRequestProperty("X-Spypaper", "1");
            c.setDoOutput(true);
            try (OutputStream o = c.getOutputStream()) {
                o.write("{}".getBytes(StandardCharsets.UTF_8));
            }
            return c.getResponseCode() != 401;
        } catch (IOException e) {
            return false;
        }
    }

    private static HttpURLConnection connect(String path) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(PANEL + path).openConnection();
        c.setConnectTimeout(1500);
        c.setReadTimeout(5000);
        return c;
    }

    // ------------------------------------------------------------------ panelin penceresi
    private WebView browser() {
        WebView w = new WebView(this);
        w.setBackgroundColor(getColor(R.color.bg));
        WebSettings s = w.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setSupportMultipleWindows(true);
        s.setJavaScriptCanOpenWindowsAutomatically(true); // playit ve Google girişi kendiliğinden açılır
        w.addJavascriptInterface(new Files(), "SpypaperApp");
        w.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                boolean mine = !r.isForMainFrame() || r.getUrl().toString().startsWith(PANEL);
                return !mine && link(r.getUrl());
            }

            @Override
            public void onPageFinished(WebView v, String url) {
                CookieManager.getInstance().flush();
            }

            @Override
            public void onReceivedError(WebView v, WebResourceRequest r, WebResourceError e) {
                if (r.isForMainFrame() && at == At.PANEL) {
                    stopped("");
                }
            }
        });
        w.setWebChromeClient(new WebChromeClient() {
            /** `window.open`: adres ancak yeni pencerede belli olur; asıl tarayıcıda açılır. */
            @Override
            public boolean onCreateWindow(WebView v, boolean dialog, boolean gesture, Message result) {
                WebView t = new WebView(Main.this);
                t.setWebViewClient(new WebViewClient() {
                    @Override
                    public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                        link(r.getUrl());
                        v.post(v::destroy);
                        return true;
                    }
                });
                ((WebView.WebViewTransport) result.obj).setWebView(t);
                result.sendToTarget();
                return true;
            }

            @Override
            public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> cb, FileChooserParams p) {
                if (picking != null) {
                    picking.onReceiveValue(null);
                }
                picking = cb;
                // ".jar" gibi uzantıları Android tanımaz; türü panel denetler
                Intent i = new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
                        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, p.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
                try {
                    startActivityForResult(i, PICK);
                } catch (ActivityNotFoundException e) {
                    picking = null;
                    return false;
                }
                return true;
            }
        });
        return w;
    }

    /** Panelin telefona dosya kaydetmesi (tarayıcıdaki indirmenin yerine). */
    private final class Files {
        @JavascriptInterface
        public void save(String name, String body) {
            runOnUiThread(() -> {
                saving = body;
                Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, name);
                try {
                    startActivityForResult(i, SAVE);
                } catch (ActivityNotFoundException e) {
                    toast(e);
                }
            });
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        boolean ok = result == RESULT_OK && data != null;
        if (request == PICK && picking != null) {
            Uri[] all = null;
            if (ok && data.getClipData() != null) {
                all = new Uri[data.getClipData().getItemCount()];
                for (int i = 0; i < all.length; i++) {
                    all[i] = data.getClipData().getItemAt(i).getUri();
                }
            } else if (ok && data.getData() != null) {
                all = new Uri[] {data.getData()};
            }
            picking.onReceiveValue(all);
            picking = null;
        } else if (request == SAVE && ok && saving != null) {
            try (OutputStream o = getContentResolver().openOutputStream(data.getData())) {
                o.write(saving.getBytes(StandardCharsets.UTF_8));
            } catch (IOException e) {
                toast(e);
            }
            saving = null;
        }
    }

    private boolean link(Uri u) {
        String s = u.getScheme();
        if ("http".equals(s) || "https".equals(s)) {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, u));
            } catch (ActivityNotFoundException e) {
                toast(e);
            }
        }
        return true;
    }

    private void toast(Exception e) {
        Toast.makeText(this, e.getMessage(), Toast.LENGTH_LONG).show();
    }

    private void settings(String app) {
        startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", app, null)));
    }

    /** Geri: panelde önceki sayfa; ilk sayfadaysa uygulama arkada kalır. */
    @Override
    public void onBackPressed() {
        if (at == At.PANEL && web.canGoBack()) {
            web.goBack();
        } else {
            moveTaskToBack(true);
        }
    }

    // ------------------------------------------------------------------ hazırlık ekranı
    private View cover() {
        int pad = dp(24);
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setPadding(pad, pad, pad, pad);
        ImageView logo = new ImageView(this);
        logo.setImageResource(R.drawable.logo);
        box.addView(logo, new LinearLayout.LayoutParams(dp(88), dp(88)));
        title = label(box, 22, R.color.text);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        text = label(box, 16, R.color.muted);
        busy = new ProgressBar(this);
        box.addView(busy, margin(LayoutParams.WRAP_CONTENT));
        code = label(box, 13, R.color.text);
        code.setTypeface(Typeface.MONOSPACE);
        code.setTextIsSelectable(true);
        code.setGravity(Gravity.START);
        code.setTextDirection(View.TEXT_DIRECTION_LTR);
        code.setBackgroundColor(getColor(R.color.field));
        code.setPadding(dp(12), dp(12), dp(12), dp(12));
        first = new Button(this);
        first.setBackgroundTintList(getColorStateList(R.color.accent));
        first.setTextColor(getColor(R.color.bg));
        second = new Button(this);
        second.setBackgroundTintList(getColorStateList(R.color.field));
        second.setTextColor(getColor(R.color.text));
        box.addView(first, margin(LayoutParams.MATCH_PARENT));
        more = label(box, 14, R.color.muted);
        box.addView(second, margin(LayoutParams.MATCH_PARENT));
        for (Button b : new Button[] {first, second}) {
            b.setAllCaps(false);
        }
        ScrollView s = new ScrollView(this);
        s.setFillViewport(true);
        s.setBackgroundColor(getColor(R.color.bg));
        s.addView(box);
        return s;
    }

    private TextView label(LinearLayout box, int size, int color) {
        TextView v = new TextView(this);
        v.setTextSize(size);
        v.setTextColor(getColor(color));
        v.setGravity(Gravity.CENTER_HORIZONTAL);
        box.addView(v, margin(LayoutParams.MATCH_PARENT));
        return v;
    }

    private LinearLayout.LayoutParams margin(int width) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(width, LayoutParams.WRAP_CONTENT);
        p.topMargin = dp(16);
        return p;
    }

    private int dp(int n) {
        return Math.round(n * getResources().getDisplayMetrics().density);
    }

    private void show(int head, int body) {
        title.setText(head);
        text.setVisibility(body == 0 ? View.GONE : View.VISIBLE);
        if (body != 0) {
            text.setText(body);
        }
        for (View v : new View[] {busy, code, more, first, second}) {
            v.setVisibility(View.GONE);
        }
        cover.setVisibility(View.VISIBLE);
    }

    private void ask(int head, int body, int label, Runnable what) {
        at = At.ASK;
        show(head, body);
        button(first, label, what);
    }

    private void button(Button b, int label, Runnable what) {
        b.setText(label);
        b.setOnClickListener(v -> what.run());
        b.setVisibility(View.VISIBLE);
    }

    private void log(String s) {
        code.setText(s);
        code.setVisibility(s.isEmpty() ? View.GONE : View.VISIBLE);
    }
}
