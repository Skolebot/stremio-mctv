package io.github.skolebot.stremiotv;

import android.content.Context;
import android.view.SurfaceView;

import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.VideoSize;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.exoplayer.DefaultLoadControl;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.exoplayer.source.MediaSource;
import androidx.media3.exoplayer.source.MergingMediaSource;

/** A trailer: a small player of its own on the film's surface. Without sound it is only something to look at. */
@UnstableApi
final class Trailer implements Player.Listener {
    final ExoPlayer player;
    final boolean sound;
    private final Tv tv;

    Trailer(Tv tv, Context context, SurfaceView film, String video, String audio, boolean sound) {
        this.tv = tv;
        this.sound = sound;
        DefaultMediaSourceFactory sources = new DefaultMediaSourceFactory(context).setDataSourceFactory(
                new DefaultHttpDataSource.Factory().setAllowCrossProtocolRedirects(true).setUserAgent("Stremio"));
        player = new ExoPlayer.Builder(context)
                .setLoadControl(new DefaultLoadControl.Builder()
                        .setBufferDurationsMs(5000, 15000, 800, 1500).setTargetBufferBytes(32 << 20).build())
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
                        .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), sound)
                .build();
        var wanted = player.getTrackSelectionParameters().buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
                .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, !sound);
        player.setTrackSelectionParameters(wanted.build());
        if (!sound) player.setVolume(0);
        player.addListener(this);
        player.setVideoSurfaceView(film);
        MediaSource from = sources.createMediaSource(item(video));
        if (sound && !audio.isEmpty()) from = new MergingMediaSource(true, from, sources.createMediaSource(item(audio)));
        player.setMediaSource(from);
        player.setPlayWhenReady(true);
        player.prepare();
    }

    /** (YouTube's links have no file extension.) */
    private static MediaItem item(String link) {
        MediaItem.Builder item = new MediaItem.Builder().setUri(link);
        if (link.contains("/manifest/hls") || link.contains(".m3u8")) item.setMimeType(MimeTypes.APPLICATION_M3U8);
        return item.build();
    }

    void release() {
        player.removeListener(this);
        player.release();
    }

    @Override
    public void onRenderedFirstFrame() { tv.trailerShows(this); }

    @Override
    public void onVideoSizeChanged(VideoSize size) { tv.fit(size, true); }

    @Override
    public void onPlaybackStateChanged(int state) {
        if (state == Player.STATE_ENDED) tv.trailerOver(this); else tv.changed();
    }

    @Override
    public void onPlayWhenReadyChanged(boolean play, int why) { tv.changed(); }

    /** Another app has the sound for a while: it stops, and says so. */
    @Override
    public void onPlaybackSuppressionReasonChanged(int reason) {
        if (reason == Player.PLAYBACK_SUPPRESSION_REASON_TRANSIENT_AUDIO_FOCUS_LOSS) player.setPlayWhenReady(false);
    }

    @Override
    public void onPositionDiscontinuity(Player.PositionInfo from, Player.PositionInfo to, int why) { tv.tellNow(); }

    @Override
    public void onPlayerError(PlaybackException error) {
        android.util.Log.i("StremioTV", "a trailer didn't play: " + error.getErrorCodeName());
        tv.trailerOver(this);
    }
}
