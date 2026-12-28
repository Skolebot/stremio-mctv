package io.github.skolebot.stremiotv;

import android.content.Context;
import android.os.Looper;

import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlaybackException;
import androidx.media3.exoplayer.ForwardingRenderer;
import androidx.media3.exoplayer.Renderer;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.DefaultAudioSink;
import androidx.media3.exoplayer.text.TextOutput;

import java.util.ArrayList;
import java.util.function.LongSupplier;

/** The usual renderers, but the subtitles can run late or early, and the sound goes through `Sound`. */
@UnstableApi
final class Renderers extends DefaultRenderersFactory {
    private final LongSupplier lateUs;
    private final Loud loud;
    /** The sound is changed, so it has to be decoded here. */
    private final boolean decoded;

    Renderers(Context context, LongSupplier lateUs, Loud loud) {
        super(context);
        this.lateUs = lateUs;
        this.loud = loud;
        decoded = loud.on();
        setExtensionRendererMode(EXTENSION_RENDERER_MODE_ON);
        setEnableDecoderFallback(true);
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
