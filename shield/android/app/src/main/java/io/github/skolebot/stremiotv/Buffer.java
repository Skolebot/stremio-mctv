package io.github.skolebot.stremiotv;

import android.app.ActivityManager;
import android.content.Context;

import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.DefaultLoadControl;

/**
 * How much of a film is kept at hand. A large film is some 11 MB a second, and all of it lies on the
 * Java heap, so it's the bytes that set the limit: up to it as many seconds as fit, never more bytes.
 */
@UnstableApi
final class Buffer {
    private static final long MB = 1 << 20;

    private Buffer() { }

    static DefaultLoadControl control(Context context) {
        ActivityManager android = context.getSystemService(ActivityManager.class);
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        android.getMemoryInfo(memory);
        long bytes = bytes(Runtime.getRuntime().maxMemory(), memory.availMem - memory.threshold, android.isLowRamDevice());
        // What was just seen is kept for going back, but not where it would take most of the room.
        int back = bytes >= 200 * MB ? 10000 : 0;
        if (Notes.on) Notes.log("buffer of " + bytes / MB + " MB, " + back / 1000 + " s of it back");
        return new DefaultLoadControl.Builder()
                // (The same least and most: it's filled up again as soon as there is room.)
                .setBufferDurationsMs(90000, 90000, 1200, 3000)
                .setTargetBufferBytes((int) bytes)
                .setPrioritizeTimeOverSizeThresholds(false)
                .setBackBuffer(back, true)
                .build();
    }

    /** Half of what the app may use and a third of what is free, at most 320 MB and at least 48. */
    private static long bytes(long heap, long free, boolean small) {
        long most = Math.min(heap / 2, (small ? 64 : 320) * MB);
        return Math.max(Math.min(48 * MB, most), Math.min(most, free / 3));
    }
}
