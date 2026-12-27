package io.github.skolebot.stremiotv;

import android.app.PendingIntent;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.PixelCopy;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowManager;
import android.widget.FrameLayout;

import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MediaItem;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.TrackGroup;
import androidx.media3.common.TrackSelectionOverride;
import androidx.media3.common.Tracks;
import androidx.media3.common.VideoSize;
import androidx.media3.common.text.CueGroup;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.exoplayer.DefaultLoadControl;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.extractor.DefaultExtractorsFactory;
import androidx.media3.ui.CaptionStyleCompat;
import androidx.media3.ui.SubtitleView;

import com.google.androidgamesdk.GameActivity;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;

/**
 * Three layers: the film at the bottom, its own subtitles over it, and on top everything the
 * Rust side draws. Here are only the lower two; what to do is told in JSON (src/player.rs).
 */
@UnstableApi
public class Tv extends GameActivity implements Player.Listener {
    static { System.loadLibrary("stremio_tv"); }

    private static final String TAG = "StremioTV";
    private static final int SMALL_W = 480, SMALL_H = 270;

    private native void said(String words);
    private native void frame(ByteBuffer pixels, int w, int h);

    private final Handler here = new Handler(Looper.getMainLooper());
    private FrameLayout stage;
    private SurfaceView film;
    private SubtitleView words;
    private ExoPlayer player;

    private boolean frames, copying;
    private Handler copier;
    /** The film as large as it is on the screen, and that with the black around it. */
    private Bitmap small, whole;
    private ByteBuffer pixels;

    @Override
    protected void onCreate(Bundle state) {
        // (What the Rust side had is gone after a restart by Android, so nothing old is put back.)
        super.onCreate(null);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        HandlerThread thread = new HandlerThread("copies");
        thread.start();
        copier = new Handler(thread.getLooper());
        small = Bitmap.createBitmap(SMALL_W, SMALL_H, Bitmap.Config.ARGB_8888);
        whole = Bitmap.createBitmap(SMALL_W, SMALL_H, Bitmap.Config.ARGB_8888);
        pixels = ByteBuffer.allocateDirect(SMALL_W * SMALL_H * 4).order(ByteOrder.nativeOrder());
        full();
        wanted(getIntent());
    }

    @Override
    protected void onCreateSurfaceView() {
        super.onCreateSurfaceView();
        // The Rust side's picture lies over everything here and lets through what it leaves clear.
        mSurfaceView.setZOrderOnTop(true);
        mSurfaceView.getHolder().setFormat(PixelFormat.TRANSLUCENT);
        stage = new FrameLayout(this);
        film = new SurfaceView(this);
        stage.addView(film, new FrameLayout.LayoutParams(-1, -1, Gravity.CENTER));
        words = new SubtitleView(this);
        words.setStyle(new CaptionStyleCompat(Color.WHITE, Color.TRANSPARENT, Color.TRANSPARENT,
                CaptionStyleCompat.EDGE_TYPE_OUTLINE, Color.BLACK, Typeface.create("sans-serif-medium", Typeface.NORMAL)));
        words.setFractionalTextSize(0.047f);
        stage.addView(words, new FrameLayout.LayoutParams(-1, -1));
        stage.setVisibility(View.INVISIBLE);
        ((FrameLayout) mSurfaceView.getParent()).addView(stage, 0, new FrameLayout.LayoutParams(-1, -1));
    }

    private void full() {
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }

    @Override
    public void onWindowFocusChanged(boolean has) {
        super.onWindowFocusChanged(has);
        if (has) full();
    }

    /** Keys of remotes that the Rust side doesn't get to see. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        String name = switch (event.getKeyCode()) {
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_HEADSETHOOK -> "playpause";
            case KeyEvent.KEYCODE_MEDIA_PLAY -> "play";
            case KeyEvent.KEYCODE_MEDIA_PAUSE -> "pause";
            case KeyEvent.KEYCODE_MEDIA_STOP -> "stop";
            case KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> "forward";
            case KeyEvent.KEYCODE_MEDIA_REWIND -> "rewind";
            case KeyEvent.KEYCODE_MEDIA_NEXT -> "next";
            default -> null;
        };
        if (name == null) return super.dispatchKeyEvent(event);
        if (event.getAction() == KeyEvent.ACTION_DOWN) say("key", "name", name);
        return true;
    }

    // ---------------------------------------------------------------- what is told

    /** Called from the Rust side, on its own thread. */
    @SuppressWarnings("unused")
    public void told(String order) {
        here.post(() -> {
            try {
                follow(new JSONObject(order));
            } catch (JSONException e) {
                Log.e(TAG, "an order that can't be read", e);
            }
        });
    }

    private void follow(JSONObject order) throws JSONException {
        String what = order.getString("do");
        if (what.equals("load")) { load(order); return; }
        if (what.equals("going")) { copier.post(() -> going(order.optJSONArray("all"))); return; }
        if (what.equals("install")) { copier.post(() -> install(new File(order.optString("file")))); return; }
        if (what.equals("leave")) { moveTaskToBack(true); return; }
        if (what.equals("frames")) {
            frames = order.getBoolean("on");
            words.animate().translationY(order.getBoolean("out") ? -0.17f * words.getHeight() : 0).setDuration(260).start();
            copy();
            return;
        }
        if (player == null) return;
        switch (what) {
            case "play" -> player.play();
            case "pause" -> player.pause();
            case "seek" -> player.seekTo(order.getLong("ms"));
            case "speed" -> player.setPlaybackSpeed((float) order.getDouble("to"));
            case "audio" -> choose(C.TRACK_TYPE_AUDIO, order.getString("id"));
            case "text" -> choose(C.TRACK_TYPE_TEXT, order.getString("id"));
            case "stop" -> stop();
        }
    }

    /** Android's list of what is being watched, which home screens show. Only this app's own rows are touched. */
    private void going(JSONArray all) {
        Uri list = Uri.parse("content://android.media.tv/watch_next_program");
        try {
            getContentResolver().delete(list, null, null);
            for (int i = 0; all != null && i < all.length(); i++) {
                JSONObject one = all.getJSONObject(i);
                boolean film = one.getString("kind").equals("movie");
                Intent open = new Intent(Intent.ACTION_VIEW).setClass(this, Tv.class)
                        .putExtra("kind", one.getString("kind")).putExtra("id", one.getString("id"));
                ContentValues row = new ContentValues();
                row.put("type", film ? 0 : 3);
                row.put("watch_next_type", 0);
                row.put("last_engagement_time_utc_millis", System.currentTimeMillis() - i * 1000L);
                row.put("title", one.getString("name"));
                row.put("short_description", one.getString("sub"));
                row.put("poster_art_uri", one.getString("picture"));
                row.put("thumbnail_uri", one.getString("other"));
                row.put("intent_uri", open.toUri(Intent.URI_INTENT_SCHEME));
                row.put("last_playback_position_millis", one.getInt("at"));
                row.put("duration_millis", one.getInt("len"));
                row.put("internal_provider_id", one.getString("id"));
                getContentResolver().insert(list, row);
            }
        } catch (Exception e) {
            // (Not every Android has that list.)
            Log.i(TAG, "what is being watched isn't listed: " + e.getClass().getSimpleName());
        }
    }

    private static final String PUT_IN = "io.github.skolebot.stremiotv.PUT_IN";

    /** Hands a new version of this app to Android, which asks whether it may go in. */
    private void install(File file) {
        PackageInstaller all = getPackageManager().getPackageInstaller();
        try {
            var how = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            how.setAppPackageName(getPackageName());
            int id = all.createSession(how);
            try (PackageInstaller.Session session = all.openSession(id)) {
                try (OutputStream to = session.openWrite("app", 0, file.length()); FileInputStream from = new FileInputStream(file)) {
                    byte[] part = new byte[1 << 16];
                    for (int n; (n = from.read(part)) > 0; ) to.write(part, 0, n);
                    session.fsync(to);
                }
                Intent back = new Intent(this, Tv.class).setAction(PUT_IN);
                int flags = PendingIntent.FLAG_UPDATE_CURRENT | (android.os.Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                session.commit(PendingIntent.getActivity(this, id, back, flags).getIntentSender());
            }
        } catch (Exception e) {
            Log.w(TAG, "the new version can't be put in: " + e.getClass().getSimpleName());
            say("kept", "why", "The new version couldn’t be put in.");
        }
    }

    /** What Android says to that. */
    private boolean putIn(Intent intent) {
        if (!PUT_IN.equals(intent.getAction())) return false;
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent ask = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (ask != null) startActivity(ask);
        } else if (status != PackageInstaller.STATUS_SUCCESS && status != PackageInstaller.STATUS_FAILURE_ABORTED) {
            Log.w(TAG, "not put in: " + status);
            say("kept", "why", "Android didn’t put the new version in.");
        }
        return true;
    }

    private void wanted(Intent intent) {
        String kind = intent.getStringExtra("kind"), id = intent.getStringExtra("id");
        if (kind != null && id != null) here.postDelayed(() -> say("open", "kind", kind, "id", id), 300);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (putIn(intent)) return;
        wanted(intent);
    }

    private int slow;

    private void load(JSONObject order) throws JSONException {
        stop();
        DefaultRenderersFactory renderers = new DefaultRenderersFactory(this)
                .setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON)
                .setEnableDecoderFallback(true);
        Map<String, String> headers = new HashMap<>();
        JSONObject given = order.getJSONObject("headers");
        String agent = "Stremio";
        for (Iterator<String> names = given.keys(); names.hasNext(); ) {
            String name = names.next();
            if (name.equalsIgnoreCase("user-agent")) agent = given.getString(name);
            else headers.put(name, given.getString(name));
        }
        // An add-on's link often sends on to another place, sometimes from https to http.
        DefaultHttpDataSource.Factory web = new DefaultHttpDataSource.Factory()
                .setAllowCrossProtocolRedirects(true).setConnectTimeoutMs(15000).setReadTimeoutMs(30000)
                .setUserAgent(agent).setDefaultRequestProperties(headers);
        DefaultLoadControl.Builder load = new DefaultLoadControl.Builder()
                .setBufferDurationsMs(20000, 90000, 1200, 3000)
                .setTargetBufferBytes(140 << 20).setBackBuffer(10000, true);
        player = new ExoPlayer.Builder(this, renderers)
                .setMediaSourceFactory(new DefaultMediaSourceFactory(web, new DefaultExtractorsFactory()))
                .setLoadControl(load.build())
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
                        .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
                .build();
        String audio = order.getString("audio"), text = order.getString("text");
        var wanted = player.getTrackSelectionParameters().buildUpon()
                .setPreferredAudioLanguage(audio.isEmpty() ? null : audio)
                .setPreferredTextLanguage(text.isEmpty() ? null : text);
        // Without a wanted language only what the film insists on (signs in a foreign language).
        if (text.isEmpty()) wanted.setIgnoredTextSelectionFlags(C.SELECTION_FLAG_DEFAULT);
        player.setTrackSelectionParameters(wanted.build());
        player.addListener(this);
        player.setVideoSurfaceView(film);
        stage.setVisibility(View.VISIBLE);
        player.setMediaItem(MediaItem.fromUri(order.getString("url")), order.getLong("at"));
        player.setPlayWhenReady(true);
        player.prepare();
        here.removeCallbacks(tell);
        here.post(tell);
    }

    private void stop() {
        here.removeCallbacks(tell);
        frames = false;
        if (player != null) {
            player.removeListener(this);
            player.release();
            player = null;
        }
        words.setCues(null);
        words.setTranslationY(0);
        stage.setVisibility(View.INVISIBLE);
    }

    private void choose(int type, String id) {
        var to = player.getTrackSelectionParameters().buildUpon()
                .clearOverridesOfType(type).setTrackTypeDisabled(type, id.isEmpty());
        if (!id.isEmpty()) {
            String[] place = id.split(":");
            TrackGroup group = player.getCurrentTracks().getGroups().get(Integer.parseInt(place[0])).getMediaTrackGroup();
            to.addOverride(new TrackSelectionOverride(group, Integer.parseInt(place[1])));
        }
        player.setTrackSelectionParameters(to.build());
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

    private final Runnable tell = new Runnable() {
        @Override
        public void run() {
            if (player == null) return;
            long len = player.getDuration();
            if (len != C.TIME_UNSET)
                say("pos", "ms", Math.max(0, player.getCurrentPosition()), "len", len, "ready", player.getBufferedPosition());
            here.postDelayed(this, 500);
        }
    };

    private void state() {
        if (player == null) return;
        int state = player.getPlaybackState();
        say("state", "playing", player.getPlayWhenReady(), "waiting", state == Player.STATE_BUFFERING || state == Player.STATE_IDLE);
    }

    @Override
    public void onPlaybackStateChanged(int state) {
        if (state == Player.STATE_ENDED) say("ended"); else state();
    }

    @Override
    public void onPlayWhenReadyChanged(boolean play, int why) { state(); }

    @Override
    public void onPositionDiscontinuity(Player.PositionInfo from, Player.PositionInfo to, int why) {
        here.removeCallbacks(tell);
        here.post(tell);
    }

    @Override
    public void onPlayerError(PlaybackException error) {
        Throwable cause = error.getCause();
        // Android was slow to take or give the screen: nothing is wrong with the source, and it stays where it was.
        if (error.errorCode == PlaybackException.ERROR_CODE_TIMEOUT && slow++ < 3) {
            Log.i(TAG, "the screen was slow; the same source goes on");
            player.prepare();
            return;
        }
        // (No links in it: they can hold keys.)
        say("failed", "why", error.getErrorCodeName() + (cause == null ? "" : " " + cause.getClass().getSimpleName()));
    }

    @Override
    public void onCues(CueGroup group) { words.setCues(group.cues); }

    @Override
    public void onVideoSizeChanged(VideoSize size) {
        if (size.width == 0 || size.height == 0) return;
        View whole = getWindow().getDecorView();
        float wide = size.width * size.pixelWidthHeightRatio / size.height;
        int w = whole.getWidth(), h = whole.getHeight();
        if (wide > (float) w / h) h = Math.round(w / wide); else w = Math.round(h * wide);
        film.setLayoutParams(new FrameLayout.LayoutParams(w, h, Gravity.CENTER));
    }

    @Override
    public void onTracksChanged(Tracks tracks) {
        JSONArray audio = new JSONArray(), text = new JSONArray();
        for (int g = 0; g < tracks.getGroups().size(); g++) {
            Tracks.Group group = tracks.getGroups().get(g);
            if (group.getType() == C.TRACK_TYPE_VIDEO && group.isSelected()) {
                Format f = group.getTrackFormat(0);
                Log.i(TAG, "picture " + f.width + "x" + f.height + " " + f.sampleMimeType + " " + f.codecs + " " + f.colorInfo);
            }
            if (group.getType() != C.TRACK_TYPE_AUDIO && group.getType() != C.TRACK_TYPE_TEXT) continue;
            for (int i = 0; i < group.length; i++) {
                if (!group.isTrackSupported(i)) continue;
                Format f = group.getTrackFormat(i);
                String label = f.label == null ? "" : f.label;
                if (group.getType() == C.TRACK_TYPE_AUDIO && label.isEmpty() && f.channelCount > 0)
                    label = f.channelCount == 1 ? "Mono" : f.channelCount == 2 ? "Stereo" : (f.channelCount - 1) + ".1";
                try {
                    (group.getType() == C.TRACK_TYPE_AUDIO ? audio : text).put(new JSONObject()
                            .put("id", g + ":" + i).put("lang", f.language == null ? "" : f.language)
                            .put("label", label).put("on", group.isTrackSelected(i)));
                } catch (JSONException ignored) { }
            }
        }
        say("tracks", "audio", audio, "text", text);
    }

    // ---------------------------------------------------------------- small copies for the glass

    private void copy() {
        if (!frames || copying || player == null || !film.getHolder().getSurface().isValid()) return;
        copying = true;
        View all = getWindow().getDecorView();
        int w = Math.max(2, Math.min(SMALL_W, SMALL_W * film.getWidth() / Math.max(1, all.getWidth())));
        int h = Math.max(2, Math.min(SMALL_H, SMALL_H * film.getHeight() / Math.max(1, all.getHeight())));
        if (small.getWidth() != w || small.getHeight() != h) small = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        try {
            PixelCopy.request(film, small, result -> {
                if (result == PixelCopy.SUCCESS) {
                    pixels.rewind();
                    Canvas canvas = new Canvas(whole);
                    canvas.drawColor(Color.BLACK);
                    canvas.drawBitmap(small, (SMALL_W - small.getWidth()) / 2f, (SMALL_H - small.getHeight()) / 2f, null);
                    whole.copyPixelsToBuffer(pixels);
                    frame(pixels, SMALL_W, SMALL_H);
                }
                here.postDelayed(() -> { copying = false; copy(); }, result == PixelCopy.SUCCESS ? 66 : 500);
            }, copier);
        } catch (IllegalArgumentException e) {
            copying = false;
        }
    }

    @Override
    protected void onStop() {
        super.onStop();
        say("away");
    }

    @Override
    protected void onDestroy() {
        stop();
        super.onDestroy();
    }
}
