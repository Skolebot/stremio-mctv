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
import android.media.AudioManager;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.SystemClock;
import android.speech.RecognizerIntent;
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
import androidx.media3.common.ColorInfo;
import androidx.media3.common.Format;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.TrackGroup;
import androidx.media3.common.TrackSelectionOverride;
import androidx.media3.common.TrackSelectionParameters;
import androidx.media3.common.Tracks;
import androidx.media3.common.VideoSize;
import androidx.media3.common.text.CueGroup;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.common.util.Util;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.exoplayer.DecoderReuseEvaluation;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.SeekParameters;
import androidx.media3.exoplayer.analytics.AnalyticsListener;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.exoplayer.video.VideoFrameMetadataListener;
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
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;

/**
 * Three layers: the film at the bottom, its own subtitles over it, and on top everything the
 * Rust side draws. Here are only the lower two; what to do is told in JSON (src/player.rs).
 */
@UnstableApi
public class Tv extends GameActivity implements Player.Listener, AnalyticsListener {
    static { System.loadLibrary("stremio_tv"); }

    private static final String TAG = "StremioTV";
    private static final int SMALL_W = 480, SMALL_H = 270;
    private static final int LISTEN = 1;
    /** So many pictures' times tell how many there are a second; to tell 59.94 from 60 takes more. */
    private static final int TIMED = 49, TIMED_FAST = 145;

    private native void said(String words);
    private native void frame(ByteBuffer pixels, int w, int h);
    /** From `Peek`'s thread; `w` is 0 if there is no picture. */
    native void peeked(ByteBuffer pixels, int w, int h, long id);

    /** The one there is: what the Rust side tells goes to it, also if Android has made the app anew. */
    private static Tv current;

    private final Handler here = new Handler(Looper.getMainLooper());
    private FrameLayout stage;
    private SurfaceView film;
    private SubtitleView words;
    private ExoPlayer player;
    private Trailer trailer;
    private Pace pace;
    private Session session;
    private Peek peek;
    private Notes notes;
    private Kept kept;

    /** What was last loaded, for a player made anew. */
    private JSONObject last;
    private boolean live, rate;
    /** The sound goes past us as it is, to a receiver or the television: it can't be made faster then. */
    private boolean direct;
    /** Not the usual speed; and whether this player was made to decode all sound itself. */
    private boolean fast, decoding;
    /** The app isn't on the screen. */
    private boolean away;
    /** That this source can't be shown was said already. */
    private boolean refused;
    private final Loud loud = new Loud();
    private volatile long lateUs;
    private boolean scrubbing;
    private long scrubbed = -1;
    /** The film waits for the television; `resume`: whether it goes on after that. */
    private boolean held, resume;
    private boolean awake;
    private Format shape;
    private float fps;
    private boolean paced;
    private String picture = "";
    /** The decoder of the picture, where it is a program and not a part of the chip. */
    private String soft = "";
    private VideoFrameMetadataListener timer;

    private boolean frames, copying;
    private Handler copier;
    /** The film as large as it is on the screen, and that with the black around it. */
    private Bitmap small, whole;
    private ByteBuffer pixels;

    @Override
    protected void onCreate(Bundle state) {
        // (What the Rust side had is gone after a restart by Android, so nothing old is put back.)
        super.onCreate(null);
        current = this;
        Notes.read();
        pace = new Pace(this, here, this::go);
        session = new Session(this, here, this);
        peek = new Peek(this);
        HandlerThread thread = new HandlerThread("copies");
        thread.start();
        copier = new Handler(thread.getLooper());
        small = Bitmap.createBitmap(SMALL_W, SMALL_H, Bitmap.Config.ARGB_8888);
        whole = Bitmap.createBitmap(SMALL_W, SMALL_H, Bitmap.Config.ARGB_8888);
        pixels = ByteBuffer.allocateDirect(SMALL_W * SMALL_H * 4).order(ByteOrder.nativeOrder());
        full();
        // (Opened again from the list of recent apps, it isn't asked for the same title again.)
        if ((getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) wanted(getIntent());
        boolean mic = getPackageManager().resolveActivity(new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH), 0) != null;
        here.postDelayed(() -> say("mic", "there", mic), 300);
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
                CaptionStyleCompat.EDGE_TYPE_OUTLINE, 0xE6000000, letters()));
        words.setFractionalTextSize(0.045f);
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
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_HEADSETHOOK,
                    KeyEvent.KEYCODE_BUTTON_X, KeyEvent.KEYCODE_BUTTON_START -> "playpause";
            case KeyEvent.KEYCODE_MEDIA_PLAY -> "play";
            case KeyEvent.KEYCODE_MEDIA_PAUSE -> "pause";
            case KeyEvent.KEYCODE_MEDIA_STOP -> "stop";
            case KeyEvent.KEYCODE_MEDIA_FAST_FORWARD, KeyEvent.KEYCODE_MEDIA_SKIP_FORWARD,
                    KeyEvent.KEYCODE_BUTTON_R1, KeyEvent.KEYCODE_BUTTON_R2 -> "forward";
            case KeyEvent.KEYCODE_MEDIA_REWIND, KeyEvent.KEYCODE_MEDIA_SKIP_BACKWARD,
                    KeyEvent.KEYCODE_BUTTON_L1, KeyEvent.KEYCODE_BUTTON_L2 -> "rewind";
            case KeyEvent.KEYCODE_MEDIA_NEXT -> "next";
            case KeyEvent.KEYCODE_MEDIA_PREVIOUS -> "previous";
            case KeyEvent.KEYCODE_CHANNEL_UP -> "channelup";
            case KeyEvent.KEYCODE_CHANNEL_DOWN -> "channeldown";
            case KeyEvent.KEYCODE_CAPTIONS -> "captions";
            case KeyEvent.KEYCODE_INFO -> "info";
            case KeyEvent.KEYCODE_GUIDE -> "guide";
            case KeyEvent.KEYCODE_SEARCH -> "search";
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
            Tv tv = current;
            if (tv == null) return;
            try {
                tv.follow(new JSONObject(order));
            } catch (JSONException e) {
                Log.e(TAG, "an order that can't be read", e);
            }
        });
    }

    private void follow(JSONObject order) throws JSONException {
        String what = order.getString("do");
        switch (what) {
            case "load" -> load(order);
            case "stop" -> stop();
            case "trailer" -> trailer(order.getString("video"), order.getString("audio"), order.getBoolean("sound"));
            case "going" -> copier.post(() -> going(order.optJSONArray("all")));
            case "install" -> copier.post(() -> install(new File(order.optString("file"))));
            case "leave" -> moveTaskToBack(true);
            case "peek" -> peek.add(order.getString("file"), order.getLong("id"));
            case "listen" -> listen();
            case "click" -> click(order.getString("way"));
            case "words" -> words(order.getLong("late"), (float) order.getDouble("size"));
            case "sound" -> sound(order.getBoolean("voices"), order.getBoolean("night"));
            case "frames" -> {
                frames = order.getBoolean("on");
                float up = (float) order.getDouble("up");
                words.animate().translationY(up < 1 ? -up * words.getHeight() : words.getTranslationY())
                        .alpha(up < 1 ? 1 : 0).setDuration(260).start();
                copy();
            }
            default -> control(what, order);
        }
    }

    /** What is done to whatever plays. */
    private void control(String what, JSONObject order) throws JSONException {
        ExoPlayer one = playing();
        if (one == null) return;
        switch (what) {
            case "play", "pause" -> {
                if (held) resume = what.equals("play");
                else one.setPlayWhenReady(what.equals("play"));
                changed();
            }
            case "seek" -> {
                long ms = order.getLong("ms");
                if (scrubbing) scrubbed = ms;
                one.seekTo(ms);
            }
            case "scrub" -> scrub(one, order.getBoolean("on"));
            case "speed" -> speed(one, (float) order.getDouble("to"));
            case "audio" -> choose(C.TRACK_TYPE_AUDIO, order.getString("id"));
            case "text" -> choose(C.TRACK_TYPE_TEXT, order.getString("id"));
        }
    }

    private ExoPlayer playing() {
        return player != null ? player : trailer != null ? trailer.player : null;
    }

    /** While places come quickly one after the other the nearest whole picture will do; the last one is then gone to exactly. */
    private void scrub(ExoPlayer one, boolean on) {
        if (on == scrubbing) return;
        scrubbing = on;
        one.setSeekParameters(on ? SeekParameters.CLOSEST_SYNC : SeekParameters.DEFAULT);
        one.setScrubbingModeEnabled(on);
        if (!on && scrubbed >= 0) one.seekTo(scrubbed);
        scrubbed = -1;
    }

    /** Android's own soft sounds for a remote, if they are on. (Never beside a film: a receiver would lose its sound for a moment.) */
    private void click(String way) {
        if (player != null || trailer != null) return;
        AudioManager audio = getSystemService(AudioManager.class);
        if (audio == null) return;
        audio.playSoundEffect(switch (way) {
            case "up" -> AudioManager.FX_FOCUS_NAVIGATION_UP;
            case "down" -> AudioManager.FX_FOCUS_NAVIGATION_DOWN;
            case "left" -> AudioManager.FX_FOCUS_NAVIGATION_LEFT;
            case "right" -> AudioManager.FX_FOCUS_NAVIGATION_RIGHT;
            default -> AudioManager.FX_KEY_CLICK;
        });
    }

    /** The app's own letters. (What they haven't, such as Arabic or Chinese, comes from Android.) */
    private Typeface letters() {
        try {
            return Typeface.createFromAsset(getAssets(), "Inter-SemiBold.otf");
        } catch (RuntimeException e) {
            return Typeface.create("sans-serif-medium", Typeface.NORMAL);
        }
    }

    private void words(long late, float size) {
        lateUs = late * 1000;
        if (size > 0) {
            words.setFractionalTextSize(0.045f * size);
            // (Some subtitles bring their own size, which would win over ours.)
            words.setApplyEmbeddedFontSizes(size == 1);
        }
    }

    private void sound(boolean voices, boolean night) {
        boolean was = loud.on();
        loud.voices = voices;
        loud.night = night;
        if (player != null && was != loud.on()) anew();
    }

    private void speed(ExoPlayer one, float to) {
        fast = to != 1;
        one.setPlaybackSpeed(to);
        if (one != player) return;
        // Dolby and DTS that aren't decoded here only know one speed. (Back at that one they may go past us again.)
        if (fast ? direct : decoding && !loud.on()) anew();
    }

    private void listen() {
        try {
            startActivityForResult(new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM), LISTEN);
        } catch (Exception e) {
            Log.i(TAG, "nothing listens: " + e.getClass().getSimpleName());
            say("spoken", "words", "");
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != LISTEN) return;
        ArrayList<String> heard = data == null ? null : data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
        say("spoken", "words", result == RESULT_OK && heard != null && !heard.isEmpty() ? heard.get(0) : "");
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
                // Begun, or else the next one of a show: a new one, or one that has been there.
                int at = one.getInt("at"), episode = one.getInt("episode");
                long when = one.getLong("when");
                row.put("watch_next_type", film || at > 0 ? 0 : one.getBoolean("fresh") ? 2 : 1);
                row.put("last_engagement_time_utc_millis", when > 0 ? when : System.currentTimeMillis() - i * 1000L);
                if (episode > 0) {
                    row.put("season_display_number", String.valueOf(one.getInt("season")));
                    row.put("episode_display_number", String.valueOf(episode));
                }
                row.put("title", one.getString("name"));
                row.put("short_description", one.getString("sub"));
                row.put("poster_art_uri", one.getString("picture"));
                row.put("thumbnail_uri", one.getString("other"));
                row.put("intent_uri", open.toUri(Intent.URI_INTENT_SCHEME));
                row.put("last_playback_position_millis", at);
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
        int id = -1;
        try {
            var how = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            how.setAppPackageName(getPackageName());
            id = all.createSession(how);
            getPreferences(MODE_PRIVATE).edit().putInt("putting", id).apply();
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
            try {
                if (id >= 0) all.abandonSession(id);
            } catch (Exception ignored) { }
            say("kept", "why", "The new version couldn’t be put in.");
        }
    }

    /** What Android says to that. */
    private boolean putIn(Intent intent) {
        if (!PUT_IN.equals(intent.getAction())) return false;
        // (Only about what this app itself asked for: anybody can send it such a word.)
        if (intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -2) != getPreferences(MODE_PRIVATE).getInt("putting", -1)) return true;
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
    private long retried;

    private void load(JSONObject order) throws JSONException {
        end();
        last = order;
        slow = 0;
        lateUs = 0;
        fast = false;
        Notes.read();
        live = order.optBoolean("live");
        rate = order.optBoolean("rate");
        // (A channel is never gone back in, and where it sends on to may not last.)
        kept = live ? null : new Kept(order.getString("url"));
        loud.voices = order.optBoolean("voices");
        loud.night = order.optBoolean("night");
        // (Otherwise the television stays as it is until the new film's pace is known.)
        if (!rate) pace.leave(film.getHolder().getSurface());
        open(live ? C.TIME_UNSET : order.getLong("at"), true, null);
    }

    /** A player for what was last loaded. */
    private void open(long at, boolean play, TrackSelectionParameters chosen) throws JSONException {
        JSONObject order = last;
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
        decoding = loud.on() || fast;
        ExoPlayer.Builder how = new ExoPlayer.Builder(this, new Renderers(this, () -> lateUs, loud, decoding))
                .setMediaSourceFactory(new DefaultMediaSourceFactory(kept == null ? web : kept.over(web), new DefaultExtractorsFactory()))
                .setLoadControl(Buffer.control(this))
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
                        .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
                // (Headphones that are gone: not on loudspeakers then.)
                .setHandleAudioBecomingNoisy(true);
        if (rate) how.setVideoChangeFrameRateStrategy(C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_OFF);
        player = how.build();
        if (chosen != null) {
            player.setTrackSelectionParameters(chosen);
        } else {
            String audio = order.getString("audio"), text = order.getString("text");
            var wanted = player.getTrackSelectionParameters().buildUpon()
                    .setPreferredAudioLanguage(audio.isEmpty() ? null : audio)
                    .setPreferredTextLanguage(text.isEmpty() ? null : text);
            // Without a wanted language only what the film insists on (signs in a foreign language).
            if (text.isEmpty()) wanted.setIgnoredTextSelectionFlags(C.SELECTION_FLAG_DEFAULT);
            player.setTrackSelectionParameters(wanted.build());
        }
        player.addListener(this);
        player.addAnalyticsListener(this);
        if (Notes.on) notes = new Notes(player, here);
        player.setVideoSurfaceView(film);
        stage.setVisibility(View.VISIBLE);
        MediaItem item = MediaItem.fromUri(order.getString("url"));
        // A channel begins where it is now.
        if (at == C.TIME_UNSET) player.setMediaItem(item);
        else player.setMediaItem(item, at);
        // (Asked for while somebody was here, and now nobody is: it waits.)
        player.setPlayWhenReady(play && !away);
        player.prepare();
        session.active(!away);
        changed();
        here.removeCallbacks(tell);
        here.post(tell);
    }

    /** The same film at the same place in a new player, which hears the sound another way. */
    private void anew() {
        long at = live ? C.TIME_UNSET : player.getCurrentPosition();
        boolean play = held ? resume : player.getPlayWhenReady();
        TrackSelectionParameters chosen = player.getTrackSelectionParameters();
        var speed = player.getPlaybackParameters();
        release();
        try {
            open(at, play, chosen);
            player.setPlaybackParameters(speed);
        } catch (JSONException e) {
            Log.e(TAG, "couldn't go on", e);
        }
    }

    private void release() {
        here.removeCallbacks(tell);
        pace.drop();
        held = false;
        scrubbing = false;
        scrubbed = -1;
        shape = null;
        timer = null;
        fps = 0;
        paced = false;
        picture = "";
        direct = false;
        refused = false;
        soft = "";
        if (notes != null) {
            notes.close();
            notes = null;
        }
        if (player != null) {
            player.removeListener(this);
            player.removeAnalyticsListener(this);
            player.release();
            player = null;
        }
        words.setCues(null);
    }

    /** Whatever plays is over. */
    private void end() {
        release();
        if (trailer != null) {
            trailer.release();
            trailer = null;
        }
        session.active(false);
        frames = false;
        words.animate().cancel();
        words.setTranslationY(0);
        words.setAlpha(1);
        keepOn();
    }

    private void stop() {
        end();
        pace.leave(film.getHolder().getSurface());
        stage.setVisibility(View.INVISIBLE);
    }

    private void trailer(String video, String audio, boolean sound) {
        boolean glass = frames;
        end();
        frames = glass;
        pace.leave(film.getHolder().getSurface());
        stage.setVisibility(View.VISIBLE);
        try {
            trailer = new Trailer(this, this, film, video, audio, sound);
        } catch (RuntimeException e) {
            Log.w(TAG, "a trailer can't be played: " + e.getClass().getSimpleName());
            stage.setVisibility(View.INVISIBLE);
            say("trailer", "on", false);
            return;
        }
        changed();
        if (sound) here.post(tell);
    }

    void trailerShows(Trailer one) {
        if (one != trailer) return;
        say("trailer", "on", true);
        copy();
    }

    /** It ended, or didn't play. */
    void trailerOver(Trailer one) {
        if (one != trailer) return;
        // (Not from within its own call.)
        here.post(() -> {
            if (one != trailer) return;
            stop();
            say("trailer", "on", false);
        });
    }

    private void choose(int type, String id) {
        if (player == null) return;
        var to = player.getTrackSelectionParameters().buildUpon()
                .clearOverridesOfType(type).setTrackTypeDisabled(type, id.isEmpty());
        if (!id.isEmpty()) {
            String[] place = id.split(":");
            var groups = player.getCurrentTracks().getGroups();
            int g = Integer.parseInt(place[0]), i = Integer.parseInt(place[1]);
            // (The order may be about the film before.)
            if (g >= groups.size() || i >= groups.get(g).length) return;
            TrackGroup group = groups.get(g).getMediaTrackGroup();
            to.addOverride(new TrackSelectionOverride(group, i));
        }
        player.setTrackSelectionParameters(to.build());
    }

    // ---------------------------------------------------------------- the picture and its pace

    @Override
    public void onVideoInputFormatChanged(AnalyticsListener.EventTime when, Format format, DecoderReuseEvaluation reuse) {
        if (player == null) return;
        shape = format;
        if (format.frameRate > 0) fps = Rate.tidy(format.frameRate);
        picture();
        if (fps > 0) {
            if (!paced) pace(fps);
        } else if (timer == null) {
            time();
        }
    }

    /** The file doesn't say how many pictures it has a second (Matroska often): their times do. */
    private void time() {
        timer = new VideoFrameMetadataListener() {
            private final long[] times = new long[TIMED_FAST];
            private int many;

            @Override
            public void onVideoFrameAboutToBeRendered(long us, long releaseNs, Format format, android.media.MediaFormat more) {
                if (many >= TIMED_FAST) return;
                times[many++] = us;
                if (many != TIMED && many != TIMED_FAST) return;
                float found = Rate.measured(Arrays.copyOf(times, many));
                if (many == TIMED && found > 55) return;
                many = TIMED_FAST;
                VideoFrameMetadataListener self = this;
                here.post(() -> timed(self, found));
            }
        };
        player.setVideoFrameMetadataListener(timer);
    }

    private void timed(VideoFrameMetadataListener from, float found) {
        if (player == null || from != timer) return;
        player.clearVideoFrameMetadataListener(from);
        if (found > 0) {
            fps = found;
            picture();
            if (!paced) pace(found);
        } else if (rate) {
            pace.leave(film.getHolder().getSurface());
        }
    }

    private void picture() {
        if (shape == null || shape.width <= 0 || shape.height <= 0) return;
        ColorInfo colour = shape.colorInfo;
        String hdr = "";
        if (MimeTypes.VIDEO_DOLBY_VISION.equals(shape.sampleMimeType)) hdr = "Dolby Vision";
        else if (colour != null && colour.colorTransfer == C.COLOR_TRANSFER_HLG) hdr = "HLG";
        else if (colour != null && colour.colorTransfer == C.COLOR_TRANSFER_ST2084 && colour.colorSpace == C.COLOR_SPACE_BT2020) hdr = "HDR10";
        // (AV1 is the one that boxes without a chip for it still try, a few pictures a second.)
        boolean jerky = !soft.isEmpty() && MimeTypes.VIDEO_AV1.equals(shape.sampleMimeType) && shape.height >= 1000;
        String now = shape.width + " " + shape.height + " " + hdr + " " + fps + jerky;
        if (now.equals(picture)) return;
        picture = now;
        say("picture", "w", shape.width, "h", shape.height, "hdr", hdr, "rate", fps, "soft", jerky);
    }

    @Override
    public void onVideoDecoderInitialized(AnalyticsListener.EventTime when, String decoder, long at, long took) {
        String name = decoder.toLowerCase(java.util.Locale.ROOT);
        soft = name.startsWith("c2.android.") || name.startsWith("omx.google.") ? decoder : "";
        picture();
    }

    @Override
    public void onAudioTrackInitialized(AnalyticsListener.EventTime when, AudioSink.AudioTrackConfig how) {
        direct = !Util.isEncodingLinearPcm(how.encoding);
        say("sound", "direct", direct);
    }

    private void pace(float fps) {
        paced = true;
        if (!rate || !pace.want(fps, film.getHolder().getSurface())) return;
        if (!held) {
            resume = player.getPlayWhenReady();
            held = true;
            player.setPlayWhenReady(false);
        }
        changed();
    }

    /** The television is ready. */
    private void go() {
        if (!held) return;
        held = false;
        if (player != null) player.setPlayWhenReady(resume);
        changed();
    }

    // ---------------------------------------------------------------- what is said

    void say(String what, Object... more) {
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
            ExoPlayer one = player != null ? player : trailer != null && trailer.sound ? trailer.player : null;
            if (one == null) return;
            long len = one.getDuration();
            boolean channel = player != null && live;
            // (A channel has no end, whatever the piece of it at hand is long.)
            if (channel || len != C.TIME_UNSET)
                say("pos", "ms", Math.max(0, one.getCurrentPosition()), "len", channel ? 0 : len, "ready", Math.max(0, one.getBufferedPosition()));
            here.postDelayed(this, 500);
        }
    };

    void tellNow() {
        here.removeCallbacks(tell);
        here.post(tell);
        session();
    }

    /** Something about playing or not: it is said, and the screen and Android are told. */
    void changed() {
        keepOn();
        session();
        ExoPlayer one = player != null ? player : trailer != null && trailer.sound ? trailer.player : null;
        if (one == null) return;
        int state = one.getPlaybackState();
        // While the television changes, the film is as good as fetching.
        say("state", "playing", held ? resume : one.getPlayWhenReady(),
                "waiting", held || state == Player.STATE_BUFFERING || state == Player.STATE_IDLE);
    }

    private void session() {
        if (player == null) return;
        session.show(held ? resume : player.getPlayWhenReady(), held || player.getPlaybackState() != Player.STATE_READY,
                Math.max(0, player.getCurrentPosition()), player.getPlaybackParameters().speed);
    }

    /** The screen is kept awake only while something is seen playing. */
    private void keepOn() {
        ExoPlayer one = player != null ? player : trailer != null && trailer.sound ? trailer.player : null;
        boolean on = false;
        if (one != null) {
            int state = one.getPlaybackState();
            on = held ? resume : one.getPlayWhenReady() && (state == Player.STATE_BUFFERING || state == Player.STATE_READY);
        }
        // (Each change is a word with Android's window server.)
        if (on == awake) return;
        awake = on;
        if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    @Override
    public void onPlaybackStateChanged(int state) {
        if (state == Player.STATE_ENDED) {
            keepOn();
            say("ended");
        } else {
            changed();
        }
    }

    @Override
    public void onPlayWhenReadyChanged(boolean play, int why) { changed(); }

    /** Another app has the sound for a while: the film pauses, and stays so. */
    @Override
    public void onPlaybackSuppressionReasonChanged(int reason) {
        if (reason == Player.PLAYBACK_SUPPRESSION_REASON_TRANSIENT_AUDIO_FOCUS_LOSS) player.setPlayWhenReady(false);
    }

    @Override
    public void onPlaybackParametersChanged(androidx.media3.common.PlaybackParameters parameters) { session(); }

    @Override
    public void onPositionDiscontinuity(Player.PositionInfo from, Player.PositionInfo to, int why) { tellNow(); }

    @Override
    public void onRenderedFirstFrame() { copy(); }

    @Override
    public void onPlayerError(PlaybackException error) {
        Throwable cause = error.getCause();
        if (Notes.on) Notes.log("failed: " + error.getErrorCodeName());
        // Android was slow to take or give the screen, or took the sound or the decoder away (the television was
        // switched off, or to something else): nothing is wrong with the source, and it stays where it was.
        boolean android = switch (error.errorCode) {
            case PlaybackException.ERROR_CODE_TIMEOUT, PlaybackException.ERROR_CODE_AUDIO_TRACK_INIT_FAILED,
                    PlaybackException.ERROR_CODE_AUDIO_TRACK_WRITE_FAILED,
                    PlaybackException.ERROR_CODE_DECODING_RESOURCES_RECLAIMED -> true;
            default -> false;
        };
        if (android) {
            long now = SystemClock.elapsedRealtime();
            if (now - retried > 60000) slow = 0;
            retried = now;
            if (slow++ < 3) {
                Log.i(TAG, "the same source goes on after " + error.getErrorCodeName());
                player.prepare();
                return;
            }
        }
        // A channel ran on past what was at hand.
        if (live && error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) {
            player.seekToDefaultPosition();
            player.prepare();
            return;
        }
        // (No links in it: they can hold keys.)
        say("failed", "why", error.getErrorCodeName() + (cause == null ? "" : " " + cause.getClass().getSimpleName()));
    }

    @Override
    public void onCues(CueGroup group) { words.setCues(group.cues); }

    @Override
    public void onVideoSizeChanged(VideoSize size) { fit(size, false); }

    /** The surface takes the picture's shape: all of it within the screen, or, for a trailer, the screen full. */
    void fit(VideoSize size, boolean full) {
        if (size.width == 0 || size.height == 0) return;
        View whole = getWindow().getDecorView();
        float wide = size.width * size.pixelWidthHeightRatio / size.height;
        int w = whole.getWidth(), h = whole.getHeight();
        if (wide > (float) w / h != full) h = Math.round(w / wide); else w = Math.round(h * wide);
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
        // Nothing here can show this picture: the player would go on with the sound alone.
        if (!refused && player != null && tracks.containsType(C.TRACK_TYPE_VIDEO) && !tracks.isTypeSelected(C.TRACK_TYPE_VIDEO)) {
            refused = true;
            player.setPlayWhenReady(false);
            say("failed", "why", "nothing decodes this picture");
        }
    }

    // ---------------------------------------------------------------- small copies for the glass

    private void copy() {
        if (!frames || copying || playing() == null || !film.getHolder().getSurface().isValid()) return;
        copying = true;
        View all = getWindow().getDecorView();
        // (A trailer is larger than the screen; what is beyond its edges is left off.)
        int w = Math.max(2, Math.min(2 * SMALL_W, SMALL_W * film.getWidth() / Math.max(1, all.getWidth())));
        int h = Math.max(2, Math.min(2 * SMALL_H, SMALL_H * film.getHeight() / Math.max(1, all.getHeight())));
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
    protected void onStart() {
        super.onStart();
        away = false;
        if (player == null) return;
        session.active(true);
        // (A television switched off and on again has forgotten the pace.)
        if (fps > 0) pace(fps);
    }

    @Override
    protected void onStop() {
        super.onStop();
        away = true;
        // Nothing plays unseen, and nothing outside can start it.
        session.active(false);
        if (trailer != null && trailer.sound) trailer.player.pause();
        else if (trailer != null) {
            stop();
            say("trailer", "on", false);
        }
        say("away");
    }

    @Override
    protected void onDestroy() {
        stop();
        if (current == this) current = null;
        here.removeCallbacksAndMessages(null);
        session.release();
        peek.close();
        copier.getLooper().quitSafely();
        super.onDestroy();
    }
}
