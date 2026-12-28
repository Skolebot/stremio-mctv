package io.github.skolebot.stremiotv;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlaybackException;
import androidx.media3.exoplayer.ForwardingRenderer;
import androidx.media3.exoplayer.Renderer;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.DefaultAudioSink;
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector;
import androidx.media3.exoplayer.text.TextOutput;
import androidx.media3.exoplayer.video.MediaCodecVideoRenderer;
import androidx.media3.exoplayer.video.VideoRendererEventListener;

import java.util.ArrayList;
import java.util.function.LongSupplier;

/** The usual renderers, but the subtitles can run late or early, and the sound goes through `Sound`. */
@UnstableApi
final class Renderers extends DefaultRenderersFactory {
    private final LongSupplier lateUs;
    private final Loud loud;
    /** The sound is changed, or goes faster, so it has to be decoded here. */
    private final boolean decoded;

    Renderers(Context context, LongSupplier lateUs, Loud loud, boolean decoded) {
        super(context);
        this.lateUs = lateUs;
        this.loud = loud;
        this.decoded = decoded;
        setExtensionRendererMode(EXTENSION_RENDERER_MODE_ON);
        setEnableDecoderFallback(true);
    }

    @Override
    protected void buildVideoRenderers(Context context, int mode, MediaCodecSelector selector, boolean fallback, Handler handler,
            VideoRendererEventListener listener, long joining, ArrayList<Renderer> out) {
        // (As in the usual ones; those that come with extensions aren't in this app.)
        out.add(new Picture(context, new MediaCodecVideoRenderer.Builder(context).setCodecAdapterFactory(getCodecAdapterFactory())
                .setMediaCodecSelector(selector).setAllowedJoiningTimeMs(joining).setEnableDecoderFallback(fallback)
                .setEventHandler(handler).setEventListener(listener).setMaxDroppedFramesToNotify(MAX_DROPPED_VIDEO_FRAME_COUNT_TO_NOTIFY)));
    }

    @Override
    protected void buildTextRenderers(Context context, TextOutput output, Looper looper, int mode, ArrayList<Renderer> out) {
        ArrayList<Renderer> usual = new ArrayList<>();
        super.buildTextRenderers(context, output, looper, mode, usual);
        for (Renderer one : usual) {
            out.add(new ForwardingRenderer(one) {
                @Override
                public void render(long positionUs, long elapsedRealtimeUs) throws ExoPlaybackException {
                    super.render(positionUs - lateUs.getAsLong(), elapsedRealtimeUs);
                }
            });
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    protected AudioSink buildAudioSink(Context context, boolean floats, boolean trackParams) {
        // A sink that doesn't know the television takes only decoded sound: Dolby and DTS can't go past us.
        DefaultAudioSink.Builder sink = decoded ? new DefaultAudioSink.Builder() : new DefaultAudioSink.Builder(context);
        return sink.setEnableFloatOutput(floats).setEnableAudioTrackPlaybackParams(trackParams)
                .setAudioProcessors(new Sound[]{new Sound(loud)}).build();
    }
}
