package io.github.skolebot.stremiotv;

import java.util.Arrays;

/** How many pictures a second a film has, and which of a television's ways of showing suits that. */
final class Rate {
    private static final float[] USUAL = {24000 / 1001f, 24, 25, 30000 / 1001f, 30, 50, 60000 / 1001f, 60};
    /** Near enough to tell 23.976 from 24, and near enough when there's nothing better. */
    private static final float CLOSE = 0.0005f, NEARLY = 0.002f;

    private Rate() { }

    /** Whether so many a second on the screen shows every picture equally long. */
    static boolean fits(float fps, float screen) {
        int times = Math.round(screen / fps);
        return times >= 1 && Math.abs(screen - times * fps) <= screen * CLOSE;
    }

    /** Which of these suits the film best; -1 if none does. */
    static int mode(float fps, float[] screens) {
        if (!(fps > 0)) return -1;
        // Films of 30 a second are shown twice over: hardly a television is at its best with 30.
        int[] order = fps > 28 && fps < 31 ? new int[]{2, 1, 3, 4, 5} : new int[]{1, 2, 3, 4, 5};
        for (float near : new float[]{CLOSE, NEARLY}) {
            for (int times : order) {
                int best = -1;
                float off = Float.MAX_VALUE;
                for (int i = 0; i < screens.length; i++) {
                    float by = Math.abs(screens[i] - times * fps);
                    if (by <= screens[i] * near && by < off) {
                        best = i;
                        off = by;
                    }
                }
                if (best >= 0) return best;
            }
        }
        return -1;
    }

    /** The usual rate this is, or 0 if it's none of them. */
    static float snap(float fps) {
        float best = 0, off = fps * 0.01f;
        for (float one : USUAL) {
            if (Math.abs(one - fps) <= off) {
                best = one;
                off = Math.abs(one - fps);
            }
        }
        return best;
    }

    /** What a source says, made exact where it's only rounded. */
    static float tidy(float fps) {
        float one = snap(fps);
        return one > 0 && Math.abs(one - fps) < fps * 0.0005f ? one : fps;
    }

    /**
     * From the times of pictures one after the other, in microseconds; 0 if they don't tell.
     * Some files keep times in whole milliseconds only (41, 42, 42 …), so it's the mean of all
     * steps near the middle one, which leaves out jumps and lost pictures.
     */
    static float measured(long[] times) {
        if (times.length < 10) return 0;
        long[] steps = new long[times.length - 1];
        for (int i = 0; i < steps.length; i++) steps[i] = times[i + 1] - times[i];
        long[] sorted = steps.clone();
        Arrays.sort(sorted);
        long middle = sorted[sorted.length / 2], sum = 0;
        int many = 0;
        for (long step : steps) {
            if (step > 0 && Math.abs(step - middle) <= 1500) {
                sum += step;
                many++;
            }
        }
        return many < steps.length / 2 ? 0 : snap(1e6f * many / sum);
    }
}
