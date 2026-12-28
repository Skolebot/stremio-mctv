package io.github.skolebot.stremiotv;

import android.app.Activity;
import android.hardware.display.DisplayManager;
import android.os.Build;
import android.os.Handler;
import android.util.Log;
import android.view.Display;
import android.view.Surface;
import android.view.WindowManager;

/** Makes the television run at the film's pace. It's black for a moment while it changes, so the film waits. */
final class Pace implements DisplayManager.DisplayListener {
    private static final String TAG = "StremioTV";
    private static final int MOST = 3000, SETTLE = 1200;

    private final Activity activity;
    private final Handler here;
    private final Runnable go;
    private final DisplayManager displays;
    private boolean waiting, seen;
    private int from;

    private final Runnable done = new Runnable() {
        @Override
        public void run() {
            drop();
            go.run();
        }
    };

    Pace(Activity activity, Handler here, Runnable go) {
        this.activity = activity;
        this.here = here;
        this.go = go;
        displays = activity.getSystemService(DisplayManager.class);
    }

    @SuppressWarnings("deprecation")
    private Display display() { return activity.getWindowManager().getDefaultDisplay(); }

    /** True: the television is changing, and `go` is called when it has. */
    boolean want(float fps, Surface surface) {
        if (!(fps > 0)) return false;
        boolean always = true;
        if (Build.VERSION.SDK_INT >= 31) {
            int may = displays.getMatchContentFrameRateUserPreference();
            if (may == DisplayManager.MATCH_CONTENT_FRAMERATE_NEVER) {
                pin(0);
                return false;
            }
            always = may != DisplayManager.MATCH_CONTENT_FRAMERATE_SEAMLESSS_ONLY;
        }
        hint(surface, fps, always);
        if (!always) {
            pin(0);
            return false;
        }
        Display.Mode now = display().getMode(), to = now;
        if (!Rate.fits(fps, now.getRefreshRate())) {
            Display.Mode[] all = display().getSupportedModes();
            float[] rates = new float[all.length];
            for (int i = 0; i < all.length; i++) {
                boolean large = all[i].getPhysicalWidth() == now.getPhysicalWidth() && all[i].getPhysicalHeight() == now.getPhysicalHeight();
                rates[i] = large ? all[i].getRefreshRate() : 0;
            }
            int best = Rate.mode(fps, rates);
            if (best < 0) {
                pin(0);
                return false;
            }
            to = all[best];
        }
        if (to.getModeId() == now.getModeId()) {
            // (What an earlier film asked for is kept, or taken over.)
            if (activity.getWindow().getAttributes().preferredDisplayModeId != 0) pin(now.getModeId());
            return false;
        }
        if (Notes.on) Notes.log("the screen goes to mode " + to.getModeId() + ", " + to.getRefreshRate() + " for " + fps);
        drop();
        from = now.getModeId();
        waiting = true;
        displays.registerDisplayListener(this, here);
        here.postDelayed(done, MOST + SETTLE);
        pin(to.getModeId());
        return true;
    }

    private void hint(Surface surface, float fps, boolean always) {
        if (Build.VERSION.SDK_INT < 30 || surface == null || !surface.isValid()) return;
        try {
            if (Build.VERSION.SDK_INT >= 31) {
                surface.setFrameRate(fps, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                        always ? Surface.CHANGE_FRAME_RATE_ALWAYS : Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS);
            } else {
                surface.setFrameRate(fps, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE);
            }
        } catch (IllegalStateException | IllegalArgumentException e) {
            Log.i(TAG, "the surface takes no pace: " + e.getClass().getSimpleName());
        }
    }

    private void pin(int mode) {
        WindowManager.LayoutParams how = activity.getWindow().getAttributes();
        if (how.preferredDisplayModeId == mode) return;
        how.preferredDisplayModeId = mode;
        activity.getWindow().setAttributes(how);
    }

    /** Nothing is waited for any more. */
    void drop() {
        here.removeCallbacks(done);
        if (waiting) displays.unregisterDisplayListener(this);
        waiting = false;
        seen = false;
    }

    /** The television goes back to how it was. */
    void leave(Surface surface) {
        drop();
        if (surface != null && surface.isValid() && Build.VERSION.SDK_INT >= 30) hint(surface, 0, false);
        pin(0);
    }

    @Override
    public void onDisplayChanged(int id) {
        if (!waiting || seen || display().getMode().getModeId() == from) return;
        seen = true;
        here.removeCallbacks(done);
        here.postDelayed(done, SETTLE);
    }

    @Override
    public void onDisplayAdded(int id) { }

    @Override
    public void onDisplayRemoved(int id) { }
}
