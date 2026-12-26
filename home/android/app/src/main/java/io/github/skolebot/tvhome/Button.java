package io.github.skolebot.tvhome;

import android.accessibilityservice.AccessibilityService;
import android.content.Intent;
import android.graphics.Bitmap;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.view.Display;
import android.view.KeyEvent;
import android.view.accessibility.AccessibilityEvent;

import java.util.Set;
import java.util.concurrent.Executors;

/** The Home button, and the few things only such a service may do. */
public class Button extends AccessibilityService {
    static Button on;

    /** The television's own home screens, which come up by themselves after it was switched on. */
    private static final Set<String> OTHERS = Set.of("com.google.android.tvlauncher", "com.google.android.leanbacklauncher",
            "com.google.android.apps.tv.launcherx", "com.android.tv.launcher");
    private static final int HOLD = 550, TWICE = 280;

    private final Handler here = new Handler(Looper.getMainLooper());
    private String front = "";
    private long last;
    private boolean held;

    private final Runnable once = () -> home("once");
    private final Runnable hold = () -> { held = true; home("held"); };

    @Override
    protected void onServiceConnected() {
        on = this;
        Home.service();
        // (After the television was switched on, its own home screen is there already.)
        home("start");
    }

    @Override
    public void onDestroy() {
        on = null;
        Home.service();
        super.onDestroy();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {
        if (event.getPackageName() == null || event.getEventType() != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) return;
        String app = event.getPackageName().toString();
        if (app.equals("android") || app.equals("com.android.systemui")) return;
        front = app;
        if (OTHERS.contains(app)) home("start");
    }

    @Override
    public void onInterrupt() { }

    @Override
    protected boolean onKeyEvent(KeyEvent event) {
        if (event.getKeyCode() != KeyEvent.KEYCODE_HOME) return false;
        if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
            held = false;
            here.postDelayed(hold, HOLD);
        } else if (event.getAction() == KeyEvent.ACTION_UP) {
            here.removeCallbacks(hold);
            if (held) return true;
            long now = event.getEventTime();
            boolean twice = now - last < TWICE + 120;
            last = twice ? 0 : now;
            here.removeCallbacks(once);
            if (twice) home("twice");
            // At home already the second press is waited for; in an app nothing is: it should feel instant.
            else if (front.equals(getPackageName())) here.postDelayed(once, TWICE);
            else home("once");
        }
        return true;
    }

    private void home(String how) {
        android.util.Log.i("TvHome", "home: " + how);
        String from = front;
        if (Build.VERSION.SDK_INT >= 30 && !from.isEmpty() && !from.equals(getPackageName()) && !OTHERS.contains(from) && !how.equals("start")) {
            takeScreenshot(Display.DEFAULT_DISPLAY, Executors.newSingleThreadExecutor(), new TakeScreenshotCallback() {
                @Override
                public void onSuccess(ScreenshotResult result) {
                    Bitmap whole = Bitmap.wrapHardwareBuffer(result.getHardwareBuffer(), result.getColorSpace());
                    if (whole != null) {
                        Bitmap soft = whole.copy(Bitmap.Config.ARGB_8888, false);
                        Home.screen(from, Bitmap.createScaledBitmap(soft, 960, 540, true));
                    }
                    result.getHardwareBuffer().close();
                }

                @Override
                public void onFailure(int code) { }
            });
            // (The picture is taken before the home screen covers it.)
            here.postDelayed(() -> open(how), 40);
        } else {
            open(how);
        }
    }

    private void open(String how) {
        startActivity(new Intent(this, Home.class).putExtra("how", how)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED | Intent.FLAG_ACTIVITY_NO_ANIMATION));
    }
}
