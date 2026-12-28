package io.github.skolebot.stremiotv;

/** What is done to the sound, one moment of all its channels at a time. Numbers from -1 to 1. */
final class Loud {
    /** Set on one thread, read on the one the sound goes through. */
    volatile boolean voices, night;

    private int channels;
    private float attack, release, recover;
    /** By how much the compressor has turned down, in dB, and by how much the limiter has, as a factor. */
    private float down, held = 1;
    private Filter[] speech, low;

    private static final float THRESHOLD = -28, RATIO = 3, MAKE_UP = 8;
    /** From here on the limiter bends, and this it never passes. */
    private static final float KNEE = 0.8f, TOP = 0.98f;
    private static final float CENTRE = db(5), OTHERS = db(-2);

    boolean on() { return voices || night; }

    private static float db(float db) { return (float) Math.pow(10, db / 20); }

    void start(int rate, int channels) {
        this.channels = channels;
        attack = after(0.012f, rate);
        release = after(0.260f, rate);
        recover = after(0.080f, rate);
        down = 0;
        held = 1;
        speech = new Filter[channels];
        low = new Filter[channels];
        for (int c = 0; c < channels; c++) {
            speech[c] = Filter.peak(rate, 2400, 0.8, 5);
            low[c] = Filter.lowShelf(rate, 150, -3);
        }
    }

    private static float after(float seconds, int rate) { return (float) (1 - Math.exp(-1 / (seconds * rate))); }

    /** Three channels, or five and more, have one in the middle for the voices: the third. */
    private boolean centred() { return channels == 3 || channels >= 5; }

    void frame(float[] sound) {
        boolean voices = this.voices, night = this.night;
        if (!voices && !night) return;
        if (voices) {
            if (centred()) {
                for (int c = 0; c < channels; c++) sound[c] *= c == 2 ? CENTRE : OTHERS;
            } else {
                for (int c = 0; c < channels; c++) sound[c] = low[c].next(speech[c].next(sound[c]));
            }
        }
        if (night) {
            float peak = peak(sound);
            float over = peak > 0 ? 20 * (float) Math.log10(peak) - THRESHOLD : 0;
            float want = over > 0 ? over * (1 - 1 / RATIO) : 0;
            down += (want - down) * (want > down ? attack : release);
            float by = db(MAKE_UP - down);
            for (int c = 0; c < channels; c++) sound[c] *= by;
        }
        // Down at once, and slowly up again: nothing ever goes past the top.
        float peak = peak(sound);
        float may = peak > KNEE ? (KNEE + (TOP - KNEE) * (float) Math.tanh((peak - KNEE) / (TOP - KNEE))) / peak : 1;
        held = may < held ? may : held + (may - held) * recover;
        if (held < 1) for (int c = 0; c < channels; c++) sound[c] *= held;
    }

    private float peak(float[] sound) {
        float peak = 0;
        for (int c = 0; c < channels; c++) peak = Math.max(peak, Math.abs(sound[c]));
        return peak;
    }

    /** A second-order filter, as in Robert Bristow-Johnson's cookbook. */
    private static final class Filter {
        private final float b0, b1, b2, a1, a2;
        private float z1, z2;

        private Filter(double b0, double b1, double b2, double a0, double a1, double a2) {
            this.b0 = (float) (b0 / a0);
            this.b1 = (float) (b1 / a0);
            this.b2 = (float) (b2 / a0);
            this.a1 = (float) (a1 / a0);
            this.a2 = (float) (a2 / a0);
        }

        static Filter peak(int rate, double at, double q, double gain) {
            double w = 2 * Math.PI * Math.min(at, rate * 0.45) / rate, a = Math.pow(10, gain / 40), alpha = Math.sin(w) / (2 * q);
            return new Filter(1 + alpha * a, -2 * Math.cos(w), 1 - alpha * a, 1 + alpha / a, -2 * Math.cos(w), 1 - alpha / a);
        }

        static Filter lowShelf(int rate, double at, double gain) {
            double w = 2 * Math.PI * at / rate, a = Math.pow(10, gain / 40), cos = Math.cos(w);
            double k = 2 * Math.sqrt(a) * Math.sin(w) / Math.sqrt(2);
            return new Filter(a * (a + 1 - (a - 1) * cos + k), 2 * a * (a - 1 - (a + 1) * cos), a * (a + 1 - (a - 1) * cos - k),
                    a + 1 + (a - 1) * cos + k, -2 * (a - 1 + (a + 1) * cos), a + 1 + (a - 1) * cos - k);
        }

        float next(float in) {
            float out = b0 * in + z1;
            z1 = b1 * in - a1 * out + z2;
            z2 = b2 * in - a2 * out;
            return out;
        }
    }
}
