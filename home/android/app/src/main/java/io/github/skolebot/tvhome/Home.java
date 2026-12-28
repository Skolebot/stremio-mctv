package io.github.skolebot.tvhome;

import android.accessibilityservice.AccessibilityService;
import android.app.ActivityManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Shader;
import android.graphics.drawable.AdaptiveIconDrawable;
import android.graphics.drawable.Drawable;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.format.DateFormat;
import android.util.Log;
import android.view.View;

import com.google.androidgamesdk.GameActivity;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.Date;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** What the home screen has to ask Android for. All that is seen is drawn by the Rust side. */
public class Home extends GameActivity {
    static { System.loadLibrary("tv_home"); }

    private static final String TAG = "TvHome";
    private static final int W = 500, H = 300;
    private static Home open;
    /** The last look at each app, only in memory. */
    private static final ConcurrentHashMap<String, Bitmap> SCREENS = new ConcurrentHashMap<>();

    private native void said(String words);
    private native void picture(String key, ByteBuffer pixels, int w, int h);

    private final Handler here = new Handler(Looper.getMainLooper());
    private final ExecutorService work = Executors.newFixedThreadPool(3);

    private final BroadcastReceiver changes = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (Intent.ACTION_TIME_TICK.equals(intent.getAction()) || Intent.ACTION_TIME_CHANGED.equals(intent.getAction())
                    || Intent.ACTION_TIMEZONE_CHANGED.equals(intent.getAction())) clock();
            else work.execute(Home.this::apps);
        }
    };

    private final ConnectivityManager.NetworkCallback net = new ConnectivityManager.NetworkCallback() {
        @Override
        public void onCapabilitiesChanged(Network network, NetworkCapabilities can) {
            say("net", "kind", can.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ? "cable" : "wifi");
        }

        @Override
        public void onLost(Network network) { say("net", "kind", "none"); }
    };

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(null);
        open = this;
        full();
        IntentFilter time = new IntentFilter(Intent.ACTION_TIME_TICK);
        time.addAction(Intent.ACTION_TIME_CHANGED);
        time.addAction(Intent.ACTION_TIMEZONE_CHANGED);
        registerReceiver(changes, time);
        IntentFilter apps = new IntentFilter(Intent.ACTION_PACKAGE_ADDED);
        apps.addAction(Intent.ACTION_PACKAGE_REMOVED);
        apps.addAction(Intent.ACTION_PACKAGE_CHANGED);
        apps.addDataScheme("package");
        registerReceiver(changes, apps);
        ConnectivityManager manager = getSystemService(ConnectivityManager.class);
        if (manager.getActiveNetwork() == null) here.post(() -> say("net", "kind", "none"));
        manager.registerDefaultNetworkCallback(net);
    }

    @Override
    protected void onDestroy() {
        if (open == this) open = null;
        unregisterReceiver(changes);
        getSystemService(ConnectivityManager.class).unregisterNetworkCallback(net);
        super.onDestroy();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        String how = intent.getStringExtra("how");
        if ("start".equals(how)) return;
        say("home", "how", how == null ? "once" : how);
    }

    @Override
    protected void onResume() {
        super.onResume();
        full();
        clock();
        service();
    }

    @Override
    public void onWindowFocusChanged(boolean has) {
        super.onWindowFocusChanged(has);
        if (has) full();
    }

    private void full() {
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] what, int[] how) {
        super.onRequestPermissionsResult(code, what, how);
        work.execute(this::shelf);
    }

    static void service() {
        Home home = open;
        if (home != null) home.say("service", "on", Button.on != null);
    }

    static void screen(String app, Bitmap picture) {
        if (SCREENS.size() > 8) SCREENS.clear();
        SCREENS.put(app, picture);
        Home home = open;
        if (home != null) home.send("screen:" + app, picture);
    }

    // ---------------------------------------------------------------- what is told

    /** Called from the Rust side, on its own thread. */
    @SuppressWarnings("unused")
    public void told(String words) {
        try {
            JSONObject order = new JSONObject(words);
            switch (order.getString("do")) {
                case "apps" -> { work.execute(this::apps); here.post(this::clock); }
                case "shelf" -> work.execute(this::shelf);
                case "picture" -> { String key = order.getString("key"), from = order.getString("from"); work.execute(() -> draw(key, from)); }
                default -> here.post(() -> {
                    try {
                        follow(order);
                    } catch (Exception e) {
                        Log.w(TAG, "that can't be done here", e);
                    }
                });
            }
        } catch (JSONException e) {
            Log.e(TAG, "an order that can't be read", e);
        }
    }

    private void follow(JSONObject order) throws JSONException {
        String app = order.optString("app");
        switch (order.getString("do")) {
            case "launch" -> {
                Intent start = getPackageManager().getLeanbackLaunchIntentForPackage(app);
                if (start == null) start = getPackageManager().getLaunchIntentForPackage(app);
                if (start != null) go(start);
            }
            case "start" -> {
                try {
                    go(Intent.parseUri(order.getString("link"), Intent.URI_INTENT_SCHEME));
                } catch (Exception e) {
                    follow(new JSONObject().put("do", "launch").put("app", app));
                }
            }
            case "info" -> go(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + app)));
            case "remove" -> go(new Intent(Intent.ACTION_DELETE, Uri.parse("package:" + app)));
            case "close" -> { SCREENS.remove(app); getSystemService(ActivityManager.class).killBackgroundProcesses(app); }
            case "system" -> system(order.getString("what"));
        }
    }

    private void go(Intent intent) {
        startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED));
        overridePendingTransition(android.R.anim.fade_in, android.R.anim.fade_out);
    }

    /** The first of these pages that this television has. */
    private void page(String... pages) {
        for (String page : pages) {
            try {
                go(new Intent(page));
                return;
            } catch (Exception ignored) { }
        }
    }

    private void system(String what) {
        Button button = Button.on;
        switch (what) {
            case "sleep" -> { if (button != null) button.performGlobalAction(AccessibilityService.GLOBAL_ACTION_LOCK_SCREEN); }
            case "power" -> { if (button != null) button.performGlobalAction(AccessibilityService.GLOBAL_ACTION_POWER_DIALOG); }
            case "network" -> page(Settings.ACTION_WIFI_SETTINGS, Settings.ACTION_WIRELESS_SETTINGS, Settings.ACTION_SETTINGS);
            case "remotes" -> page("com.google.android.intent.action.CONNECT_INPUT", Settings.ACTION_BLUETOOTH_SETTINGS, Settings.ACTION_SETTINGS);
            case "display" -> page("com.android.tv.settings.DISPLAY_SOUND", Settings.ACTION_DISPLAY_SETTINGS, Settings.ACTION_SOUND_SETTINGS, Settings.ACTION_SETTINGS);
            case "access" -> page(Settings.ACTION_ACCESSIBILITY_SETTINGS, Settings.ACTION_SETTINGS);
            case "listings" -> requestPermissions(new String[]{"android.permission.READ_TV_LISTINGS"}, 1);
            default -> page(Settings.ACTION_SETTINGS);
        }
    }

    // ---------------------------------------------------------------- what is said

    private void say(String what, Object... more) {
        try {
            JSONObject words = new JSONObject().put("t", what);
            for (int i = 0; i < more.length; i += 2) words.put((String) more[i], more[i + 1]);
            said(words.toString());
        } catch (JSONException e) {
            Log.e(TAG, "couldn't say it", e);
        }
    }

    private void clock() {
        Date now = new Date();
        say("clock", "time", DateFormat.getTimeFormat(this).format(now),
                "date", DateFormat.format(DateFormat.getBestDateTimePattern(Locale.getDefault(), "EEEE d MMMM"), now).toString());
    }

    private void apps() {
        PackageManager manager = getPackageManager();
        JSONArray all = new JSONArray();
        Set<String> had = new HashSet<>();
        had.add(getPackageName());
        for (String kind : new String[]{Intent.CATEGORY_LEANBACK_LAUNCHER, Intent.CATEGORY_LAUNCHER}) {
            List<ResolveInfo> found = manager.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(kind), 0);
            for (ResolveInfo one : found) {
                ApplicationInfo app = one.activityInfo.applicationInfo;
                boolean tv = kind.equals(Intent.CATEGORY_LEANBACK_LAUNCHER);
                boolean system = (app.flags & ApplicationInfo.FLAG_SYSTEM) != 0;
                // Of the apps for phones only those the person put here.
                if (app.packageName.equals("com.android.tv.settings") || !tv && system || !had.add(app.packageName)) continue;
                try {
                    all.put(new JSONObject().put("id", app.packageName).put("name", app.loadLabel(manager).toString()).put("tv", tv).put("system", system));
                } catch (JSONException ignored) { }
            }
        }
        say("apps", "all", all);
    }

    /** What apps recommend, and what was begun in them: Android's own lists, which the apps fill. */
    private void shelf() {
        JSONArray all = new JSONArray();
        boolean allowed = checkSelfPermission("android.permission.READ_TV_LISTINGS") == PackageManager.PERMISSION_GRANTED;
        if (allowed) {
            read(all, "content://android.media.tv/watch_next_program", true);
            read(all, "content://android.media.tv/preview_program", false);
        }
        say("shelf", "all", all, "allowed", allowed);
    }

    private void read(JSONArray all, String from, boolean begun) {
        List<JSONObject> found = new ArrayList<>();
        try (Cursor rows = getContentResolver().query(Uri.parse(from), null, null, null, null)) {
            while (rows != null && rows.moveToNext() && found.size() < 400) {
                String app = text(rows, "package_name"), picture = text(rows, "poster_art_uri"), link = text(rows, "intent_uri"), title = text(rows, "title");
                // (Two links: the second is for when the first has no picture.)
                String second = text(rows, "thumbnail_uri");
                picture = picture.isEmpty() ? second : second.isEmpty() ? picture : picture + "\n" + second;
                if (app.isEmpty() || picture.isEmpty() || link.isEmpty()) continue;
                double at = number(rows, "last_playback_position_millis"), len = number(rows, "duration_millis");
                found.add(new JSONObject().put("app", app).put("title", title).put("sub", text(rows, "short_description")).put("picture", picture)
                        .put("link", link).put("begun", begun).put("progress", begun && len > 0 ? Math.min(1, at / len) : 0)
                        .put("when", number(rows, "last_engagement_time_utc_millis")));
            }
        } catch (Exception e) {
            Log.w(TAG, "no recommendations: " + e.getClass().getSimpleName());
        }
        // What was watched last comes first, whichever app it was in.
        if (begun) found.sort((a, b) -> Double.compare(b.optDouble("when"), a.optDouble("when")));
        for (JSONObject one : found) all.put(one);
    }

    private static String text(Cursor row, String name) {
        int column = row.getColumnIndex(name);
        String text = column < 0 ? null : row.getString(column);
        return text == null ? "" : text;
    }

    private static double number(Cursor row, String name) {
        int column = row.getColumnIndex(name);
        return column < 0 ? 0 : row.getDouble(column);
    }

    // ---------------------------------------------------------------- pictures

    private void draw(String key, String from) {
        int two = from.indexOf('\n');
        try {
            Bitmap made = key.startsWith("app:") ? app(from) : key.startsWith("screen:") ? SCREENS.get(from.substring(7)) : fetch(two < 0 ? from : from.substring(0, two));
            if (made != null) {
                send(key, made);
                return;
            }
        } catch (Exception | OutOfMemoryError e) {
            if (two >= 0) { draw(key, from.substring(two + 1)); return; }
            Log.w(TAG, "no picture: " + e.getClass().getSimpleName());
        }
        say("nopicture", "key", key);
    }

    private void send(String key, Bitmap made) {
        Bitmap plain = made.getConfig() == Bitmap.Config.ARGB_8888 ? made : made.copy(Bitmap.Config.ARGB_8888, false);
        ByteBuffer pixels = ByteBuffer.allocateDirect(plain.getWidth() * plain.getHeight() * 4).order(ByteOrder.nativeOrder());
        plain.copyPixelsToBuffer(pixels);
        picture(key, pixels, plain.getWidth(), plain.getHeight());
    }

    /** An app as tvOS shows it: its banner, or its icon on a ground of its own colour. */
    private Bitmap app(String id) throws PackageManager.NameNotFoundException {
        PackageManager manager = getPackageManager();
        Bitmap made = Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(made);
        Drawable banner = null;
        Intent start = manager.getLeanbackLaunchIntentForPackage(id);
        if (start != null && start.getComponent() != null) banner = manager.getActivityBanner(start.getComponent());
        if (banner == null) banner = manager.getApplicationBanner(id);
        if (banner != null && banner.getIntrinsicWidth() > banner.getIntrinsicHeight()) {
            // Banners are a little wider than these icons: half of that is cut off, half pressed together, which nobody sees.
            float k = (float) H / banner.getIntrinsicHeight();
            int w = Math.round(banner.getIntrinsicWidth() * k), h = H;
            w = Math.abs(w - W) < W / 8 ? (w + W) / 2 : w;
            if (w < W) { h = H * W / w; w = W; }
            canvas.drawColor(Color.rgb(30, 30, 34));
            banner.setBounds((W - w) / 2, (H - h) / 2, (W + w) / 2, (H + h) / 2);
            banner.draw(canvas);
            return made;
        }
        Drawable icon = manager.getApplicationIcon(id);
        if (icon instanceof AdaptiveIconDrawable both && both.getBackground() != null && both.getForeground() != null) {
            both.getBackground().setBounds(0, (H - W) / 2, W, (H + W) / 2);
            both.getBackground().draw(canvas);
            int side = Math.round(H * 1.22f);
            both.getForeground().setBounds((W - side) / 2, (H - side) / 2, (W + side) / 2, (H + side) / 2);
            both.getForeground().draw(canvas);
            return made;
        }
        int side = 176;
        Bitmap small = Bitmap.createBitmap(32, 32, Bitmap.Config.ARGB_8888);
        icon.setBounds(0, 0, 32, 32);
        icon.draw(new Canvas(small));
        long r = 0, g = 0, b = 0, many = 0;
        for (int i = 0; i < 1024; i++) {
            int c = small.getPixel(i % 32, i / 32), a = Color.alpha(c);
            // (White and black say little about an app.)
            int most = Math.max(Color.red(c), Math.max(Color.green(c), Color.blue(c))), least = Math.min(Color.red(c), Math.min(Color.green(c), Color.blue(c)));
            long weight = (long) a * (most - least + 8);
            r += Color.red(c) * weight; g += Color.green(c) * weight; b += Color.blue(c) * weight; many += weight;
        }
        many = Math.max(1, many);
        int top = Color.rgb((int) (r / many * 0.75), (int) (g / many * 0.75), (int) (b / many * 0.75));
        int low = Color.rgb((int) (r / many * 0.38), (int) (g / many * 0.38), (int) (b / many * 0.38));
        Paint paint = new Paint();
        paint.setShader(new LinearGradient(0, 0, 0, H, top, low, Shader.TileMode.CLAMP));
        canvas.drawRect(0, 0, W, H, paint);
        icon.setBounds((W - side) / 2, (H - side) / 2, (W + side) / 2, (H + side) / 2);
        icon.draw(canvas);
        return made;
    }

    private static byte[] whole(InputStream in) throws java.io.IOException {
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        byte[] part = new byte[16384];
        for (int many; (many = in.read(part)) > 0 && out.size() < 12 << 20; ) out.write(part, 0, many);
        return out.toByteArray();
    }

    private Bitmap fetch(String from) throws Exception {
        byte[] bytes;
        InputStream in;
        if (from.startsWith("http")) {
            HttpURLConnection web = (HttpURLConnection) new URL(from).openConnection();
            web.setConnectTimeout(8000);
            web.setReadTimeout(12000);
            in = web.getInputStream();
        } else {
            in = getContentResolver().openInputStream(Uri.parse(from));
        }
        if (in == null) return null;
        try (InputStream all = in) {
            bytes = whole(all);
        }
        BitmapFactory.Options size = new BitmapFactory.Options();
        size.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, size);
        BitmapFactory.Options load = new BitmapFactory.Options();
        load.inSampleSize = Math.max(1, Integer.highestOneBit(Math.max(1, Math.min(size.outWidth / 480, size.outHeight / 270))));
        Bitmap whole = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, load);
        if (whole == null) return null;
        float k = Math.min(1f, 640f / whole.getWidth());
        return Bitmap.createScaledBitmap(whole, Math.max(1, Math.round(whole.getWidth() * k)), Math.max(1, Math.round(whole.getHeight() * k)), true);
    }
}
