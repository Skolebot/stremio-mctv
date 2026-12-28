package io.github.skolebot.stremiotv;

import android.os.Handler;
import android.os.SystemClock;
import android.util.Log;

import androidx.media3.common.Player;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.HttpDataSource;
import androidx.media3.exoplayer.DecoderCounters;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.analytics.AnalyticsListener;
import androidx.media3.exoplayer.source.LoadEventInfo;
import androidx.media3.exoplayer.source.MediaLoadData;

import java.io.IOException;

/**
 * What the player does, in the log, for whoever looks for a fault: `adb shell setprop debug.stremiotv.log 1`,
 * from the next load on. No links, no names of films.
 */
@UnstableApi
final class Notes implements AnalyticsListener, Runnable {
    static volatile boolean on;

    private final ExoPlayer player;
    private final Handler here;
    private long sought;
    private int dropped, dry;

    @SuppressWarnings("PrivateApi")
    static void read() {
        try {
            on = "1".equals(Class.forName("android.os.SystemProperties").getMethod("get", String.class)
                    .invoke(null, "debug.stremiotv.log"));
        } catch (Exception e) {
            on = false;
        }
    }

    static void log(String words) { Log.i("StremioTV", words); }

    /** The kind of a fault, and what the server answered; never its words, which can hold the link. */
    static String why(IOException e) {
        if (e instanceof HttpDataSource.InvalidResponseCodeException answer) return "answer " + answer.responseCode;
        Throwable cause = e.getCause();
        return (cause != null ? cause : e).getClass().getSimpleName();
    }

    Notes(ExoPlayer player, Handler here) {
        this.player = player;
        this.here = here;
        player.addAnalyticsListener(this);
        here.postDelayed(this, 1000);
    }

    void close() {
        here.removeCallbacks(this);
        player.removeAnalyticsListener(this);
    }

    @Override
    public void run() {
        DecoderCounters counters = player.getVideoDecoderCounters();
        if (counters != null) {
            counters.ensureUpdated();
            int now = counters.droppedBufferCount;
            if (now > dropped) log("pictures dropped: " + (now - dropped));
            dropped = now;
        }
        if (dry > 0) log("sound ran dry: " + dry);
        dry = 0;
        here.postDelayed(this, 1000);
    }

    @Override
    public void onPlaybackStateChanged(EventTime when, int state) {
        String name = state == Player.STATE_BUFFERING ? "buffering" : state == Player.STATE_READY ? "ready" : state == Player.STATE_ENDED ? "ended" : "idle";
        log(name + " at " + when.currentPlaybackPositionMs + " ms, " + when.totalBufferedDurationMs + " ms ahead");
    }

    @Override
    public void onPlayWhenReadyChanged(EventTime when, boolean play, int why) { log((play ? "play" : "pause") + ", reason " + why); }

    @Override
    public void onPlaybackSuppressionReasonChanged(EventTime when, int reason) { log("held back, reason " + reason); }

    @Override
    public void onPositionDiscontinuity(EventTime when, Player.PositionInfo from, Player.PositionInfo to, int reason) {
        if (reason != Player.DISCONTINUITY_REASON_SEEK) return;
        sought = SystemClock.elapsedRealtime();
        log("seek from " + from.positionMs + " to " + to.positionMs);
    }

    @Override
    public void onRenderedFirstFrame(EventTime when, Object output, long renderMs) {
        log(sought > 0 ? "seek done after " + (SystemClock.elapsedRealtime() - sought) + " ms" : "first picture");
        sought = 0;
    }

    @Override
    public void onVideoDecoderInitialized(EventTime when, String name, long atMs, long tookMs) { log("picture decoder " + name); }

    @Override
    public void onAudioDecoderInitialized(EventTime when, String name, long atMs, long tookMs) { log("sound decoder " + name); }

    @Override
    public void onAudioUnderrun(EventTime when, int size, long sizeMs, long sinceMs) { dry++; }

    @Override
    public void onLoadError(EventTime when, LoadEventInfo load, MediaLoadData data, IOException error, boolean cancelled) {
        log("load error: " + why(error));
    }
}
