package io.github.skolebot.stremiotv;

import android.content.Context;
import android.hardware.display.DisplayManager;
import android.media.MediaCodecInfo.CodecProfileLevel;
import android.media.MediaFormat;
import android.util.Pair;
import android.view.Display;

import androidx.media3.common.Format;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.util.CodecSpecificDataUtil;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.mediacodec.MediaCodecInfo;
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector;
import androidx.media3.exoplayer.mediacodec.MediaCodecUtil;
import androidx.media3.exoplayer.video.MediaCodecVideoRenderer;

import java.util.List;

/**
 * The usual pictures, and one more kind: Dolby Vision as it is on discs (profile 7) has an ordinary HDR10 picture at its
 * heart. Where the box or the television can't show all of it, that is played instead of nothing.
 */
@UnstableApi
final class Picture extends MediaCodecVideoRenderer {
    private final Context context;
    private Boolean whole;

    Picture(Context context, Builder how) {
        super(how);
        this.context = context;
    }

    private Format plain(Format format) {
        if (!MimeTypes.VIDEO_DOLBY_VISION.equals(format.sampleMimeType)) return format;
        Pair<Integer, Integer> kind = CodecSpecificDataUtil.getCodecProfileAndLevel(format);
        if (kind == null || kind.first != CodecProfileLevel.DolbyVisionProfileDvheDtb) return format;
        if (whole == null) whole = shows() && decodes(format);
        return whole ? format : format.buildUpon().setSampleMimeType(MimeTypes.VIDEO_H265).setCodecs(null).build();
    }

    private boolean shows() {
        DisplayManager all = (DisplayManager) context.getSystemService(Context.DISPLAY_SERVICE);
        Display one = all == null ? null : all.getDisplay(Display.DEFAULT_DISPLAY);
        if (one == null || !one.isHdr()) return false;
        for (int kind : one.getHdrCapabilities().getSupportedHdrTypes())
            if (kind == Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION) return true;
        return false;
    }

    private static boolean decodes(Format format) {
        try {
            for (MediaCodecInfo one : MediaCodecUtil.getDecoderInfos(MimeTypes.VIDEO_DOLBY_VISION, false, false))
                if (one.isFormatSupported(format)) return true;
        } catch (MediaCodecUtil.DecoderQueryException ignored) { }
        return false;
    }

    @Override
    protected int supportsFormat(MediaCodecSelector selector, Format format) throws MediaCodecUtil.DecoderQueryException {
        return super.supportsFormat(selector, plain(format));
    }

    @Override
    protected List<MediaCodecInfo> getDecoderInfos(MediaCodecSelector selector, Format format, boolean secure)
            throws MediaCodecUtil.DecoderQueryException {
        return super.getDecoderInfos(selector, plain(format), secure);
    }

    @Override
    protected MediaFormat getMediaFormat(Format format, String mime, CodecMaxValues most, float rate, boolean plainly, int tunnel) {
        return super.getMediaFormat(plain(format), mime, most, rate, plainly, tunnel);
    }
}
