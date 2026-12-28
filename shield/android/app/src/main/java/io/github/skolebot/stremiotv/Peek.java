package io.github.skolebot.stremiotv;

import android.graphics.Bitmap;
import android.media.MediaMetadataRetriever;
import android.util.Log;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayDeque;

/** Draws single pictures of the film from small files, one at a time, the newest first. */
final class Peek extends Thread {
    private static final String TAG = "StremioTV";
    private static final int WIDE = 384, HIGH = 216, MOST = 3;

    private record Wanted(String file, long id) { }

    private final Tv tv;
    private final ArrayDeque<Wanted> waiting = new ArrayDeque<>();
    private boolean closed;

    Peek(Tv tv) {
        super("peek");
        this.tv = tv;
        start();
    }

    void add(String file, long id) {
        Wanted old = null;
        synchronized (this) {
            waiting.addFirst(new Wanted(file, id));
            if (waiting.size() > MOST) old = waiting.removeLast();
            notify();
        }
        // Every one gets an answer, also one that was never looked at.
        if (old != null) none(old);
    }

    synchronized void close() {
        closed = true;
        for (Wanted one : waiting) new File(one.file).delete();
        waiting.clear();
        notify();
    }

    @Override
    public void run() {
        while (true) {
            Wanted next;
            synchronized (this) {
                while (waiting.isEmpty() && !closed) {
                    try {
                        wait();
                    } catch (InterruptedException e) {
                        return;
                    }
                }
                if (closed) return;
                next = waiting.removeFirst();
            }
            draw(next);
        }
    }

    private void none(Wanted one) {
        new File(one.file).delete();
        tv.peeked(ByteBuffer.allocateDirect(4), 0, 0, one.id);
    }

    private void draw(Wanted one) {
        MediaMetadataRetriever from = new MediaMetadataRetriever();
        try {
            from.setDataSource(one.file);
            Bitmap picture = from.getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, WIDE, HIGH);
            if (picture == null) {
                none(one);
                return;
            }
            // (Not every Android keeps the picture's shape, so it's taken from the file.)
            int w = number(from, MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH), h = number(from, MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT);
            if (number(from, MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION) % 180 != 0) {
                int was = w;
                w = h;
                h = was;
            }
            if (w <= 0 || h <= 0) {
                w = picture.getWidth();
                h = picture.getHeight();
            }
            float by = Math.min((float) WIDE / w, (float) HIGH / h);
            picture = Bitmap.createScaledBitmap(picture, Math.max(1, Math.round(w * by)), Math.max(1, Math.round(h * by)), true);
            if (picture.getConfig() != Bitmap.Config.ARGB_8888) picture = picture.copy(Bitmap.Config.ARGB_8888, false);
            ByteBuffer pixels = ByteBuffer.allocateDirect(picture.getWidth() * picture.getHeight() * 4).order(ByteOrder.nativeOrder());
            picture.copyPixelsToBuffer(pixels);
            new File(one.file).delete();
            tv.peeked(pixels, picture.getWidth(), picture.getHeight(), one.id);
        } catch (Exception | OutOfMemoryError e) {
            Log.i(TAG, "a picture couldn't be drawn: " + e.getClass().getSimpleName());
            none(one);
        } finally {
            try {
                from.release();
            } catch (Exception ignored) { }
        }
    }

    private static int number(MediaMetadataRetriever from, int key) {
        String said = from.extractMetadata(key);
        try {
            return said == null ? 0 : Integer.parseInt(said);
        } catch (NumberFormatException e) {
            return 0;
        }
    }
}
