package io.github.skolebot.stremiotv;

import androidx.media3.common.C;
import androidx.media3.common.audio.BaseAudioProcessor;
import androidx.media3.common.util.UnstableApi;

import java.nio.ByteBuffer;

/** Puts the decoded sound through `Loud` on its way out. */
@UnstableApi
final class Sound extends BaseAudioProcessor {
    private final Loud loud;
    private float[] moment = new float[0];

    Sound(Loud loud) { this.loud = loud; }

    @Override
    protected AudioFormat onConfigure(AudioFormat in) {
        boolean can = in.encoding == C.ENCODING_PCM_16BIT || in.encoding == C.ENCODING_PCM_FLOAT;
        return loud.on() && can ? in : AudioFormat.NOT_SET;
    }

    @Override
    protected void onFlush() {
        if (inputAudioFormat.channelCount <= 0) return;
        moment = new float[inputAudioFormat.channelCount];
        loud.start(inputAudioFormat.sampleRate, moment.length);
    }

    @Override
    public void queueInput(ByteBuffer in) {
        boolean floats = inputAudioFormat.encoding == C.ENCODING_PCM_FLOAT;
        int each = moment.length * (floats ? 4 : 2);
        int many = in.remaining() / each;
        if (many == 0) return;
        ByteBuffer out = replaceOutputBuffer(many * each);
        for (int i = 0; i < many; i++) {
            for (int c = 0; c < moment.length; c++) moment[c] = floats ? in.getFloat() : in.getShort() / 32768f;
            loud.frame(moment);
            for (float one : moment) {
                if (floats) out.putFloat(one);
                else out.putShort((short) Math.max(-32768, Math.min(32767, Math.round(one * 32768))));
            }
        }
        out.flip();
    }
}
