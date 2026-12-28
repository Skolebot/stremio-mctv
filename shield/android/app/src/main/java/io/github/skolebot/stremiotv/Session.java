package io.github.skolebot.stremiotv;

import android.content.Context;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Handler;

/** What Android and the Assistant are told about the film, and what they ask for. */
final class Session {
    private static final long CAN = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
            | PlaybackState.ACTION_STOP | PlaybackState.ACTION_SEEK_TO | PlaybackState.ACTION_FAST_FORWARD
            | PlaybackState.ACTION_REWIND | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS;

    private final MediaSession session;

    Session(Context context, Handler here, Tv tv) {
        session = new MediaSession(context, "StremioTV");
        session.setCallback(new MediaSession.Callback() {
            @Override
            public void onPlay() { tv.say("key", "name", "play"); }
            @Override
            public void onPause() { tv.say("key", "name", "pause"); }
            @Override
            public void onStop() { tv.say("key", "name", "stop"); }
            @Override
            public void onFastForward() { tv.say("key", "name", "forward"); }
            @Override
            public void onRewind() { tv.say("key", "name", "rewind"); }
            @Override
            public void onSkipToNext() { tv.say("key", "name", "next"); }
            @Override
            public void onSkipToPrevious() { tv.say("key", "name", "previous"); }
            @Override
            public void onSeekTo(long ms) { tv.say("seek", "ms", Math.max(0, ms)); }
        }, here);
    }

    void show(boolean playing, boolean waiting, long at, float speed) {
        int state = !playing ? PlaybackState.STATE_PAUSED : waiting ? PlaybackState.STATE_BUFFERING : PlaybackState.STATE_PLAYING;
        session.setPlaybackState(new PlaybackState.Builder().setActions(CAN)
                .setState(state, at, state == PlaybackState.STATE_PLAYING ? speed : 0).build());
    }

    void active(boolean on) { session.setActive(on); }

    void release() { session.release(); }
}
