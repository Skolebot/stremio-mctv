package io.github.skolebot.stremiotv;

import android.net.Uri;

import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.DataSpec;
import androidx.media3.datasource.HttpDataSource;
import androidx.media3.datasource.TransferListener;

import java.io.IOException;
import java.util.List;
import java.util.Map;

/**
 * Where a link led. An add-on's link sends on to the file itself, and asking the add-on again for every
 * place in the film is slow and soon refused. Only the one address that was loaded is remembered:
 * what a playlist names is asked for as it is. The headers go along as they did when sent on.
 */
@UnstableApi
final class Kept {
    private final Uri from;
    private volatile Uri to;

    Kept(String link) { from = Uri.parse(link); }

    DataSource.Factory over(DataSource.Factory web) {
        return () -> new Source(web.createDataSource());
    }

    private final class Source implements DataSource {
        private final DataSource web;

        Source(DataSource web) { this.web = web; }

        @Override
        public long open(DataSpec wanted) throws IOException {
            if (!wanted.uri.equals(from)) return web.open(wanted);
            Uri there = to;
            if (there != null) {
                try {
                    long length = web.open(wanted.withUri(there));
                    to = web.getUri();
                    return length;
                } catch (HttpDataSource.HttpDataSourceException e) {
                    // (Given up by the player: nothing is wrong with the place.)
                    if (Thread.currentThread().isInterrupted()) throw e;
                    if (Notes.on) Notes.log("the kept place is gone: " + Notes.why(e));
                    to = null;
                    web.close();
                }
            }
            long length = web.open(wanted);
            to = web.getUri();
            if (Notes.on) Notes.log(from.equals(to) ? "opened where it is" : "sent on; the place is kept");
            return length;
        }

        @Override
        public int read(byte[] into, int offset, int length) throws IOException { return web.read(into, offset, length); }

        @Override
        public Uri getUri() { return web.getUri(); }

        @Override
        public Map<String, List<String>> getResponseHeaders() { return web.getResponseHeaders(); }

        @Override
        public void addTransferListener(TransferListener listener) { web.addTransferListener(listener); }

        @Override
        public void close() throws IOException { web.close(); }
    }
}
