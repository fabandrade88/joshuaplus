// Decodes the pictures of a film, has them drawn, and compresses them again.
package app.joshuaplus.phone

import android.graphics.Bitmap
import android.media.MediaCodec
import android.media.MediaCodecInfo.CodecCapabilities
import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.view.Surface
import java.nio.ByteBuffer

private const val WAIT_US = 5_000L

/** So many times nothing happened: five seconds, without the time in which Android stopped the app. */
private const val STUCK = 1_000

/** Not for a screen: as fast as it can, behind whatever is. */
private const val NO_HURRY = 1

/** The formats decoder and encoder have in common, so that nothing converts the colours. */
private val COLOURS = listOf(
    MediaFormat.KEY_COLOR_STANDARD to MediaFormat.COLOR_STANDARD_BT709,
    MediaFormat.KEY_COLOR_RANGE to MediaFormat.COLOR_RANGE_LIMITED,
    MediaFormat.KEY_COLOR_TRANSFER to MediaFormat.COLOR_TRANSFER_SDR_VIDEO,
)

/** Shows the pictures from [first] to [last] of a film on [onto], in their order. */
private class Decoding(private val film: FilmReader, first: Int, private val last: Int, onto: Surface) : AutoCloseable {
    private val decoder = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    private val info = MediaCodec.BufferInfo()
    private val firstUs = film.pictures[first].timeUs
    private var next = film.keyBefore(first)

    var over = false
        private set

    init {
        val format = film.format
        format.setInteger(MediaFormat.KEY_PRIORITY, NO_HURRY)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) format.setInteger(MediaFormat.KEY_ALLOW_FRAME_DROP, 0)
        decoder.configure(format, onto, null, 0)
        decoder.start()
    }

    /** Hands over the data of one more picture. `false` if there is no room, or none. */
    fun feed(): Boolean {
        if (next > last + 1) return false
        val index = decoder.dequeueInputBuffer(0)
        if (index < 0) return false
        val picture = film.pictures.getOrNull(next).takeIf { next <= last }
        if (picture == null) {
            decoder.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
        } else {
            film.read(picture, decoder.getInputBuffer(index)!!)
            decoder.queueInputBuffer(index, 0, picture.bytes, picture.timeUs, 0)
        }
        next++
        return true
    }

    /** Shows one more picture if there is one, and calls [shown] with its time. */
    fun show(shown: (Long) -> Unit): Boolean {
        val index = decoder.dequeueOutputBuffer(info, WAIT_US)
        if (index < 0) return false
        val wanted = info.size > 0 && info.presentationTimeUs >= firstUs
        over = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
        decoder.releaseOutputBuffer(index, wanted)
        if (wanted) shown(info.presentationTimeUs)
        return true
    }

    override fun close() = decoder.release()
}

/** The pictures from [first] to [last] of a film as [look] wants them, from 0 on. */
internal class DrawnPictures(private val film: FilmReader, first: Int, last: Int, look: Look) : Packets {
    private val encoder = encoder(look)
    private val surface: Surface
    private val painter: Painter
    private val decoding: Decoding
    private val info = MediaCodec.BufferInfo()
    private val waiting = ArrayDeque<Packet>()
    private val firstUs = film.pictures[first].timeUs
    private var signalled = false
    private var over = false

    override lateinit var format: MediaFormat
        private set
    override var packet: Packet? = null
        private set

    init {
        surface = encoder.createInputSurface()
        encoder.start()
        painter = Painter(look, film, surface)
        decoding = Decoding(film, first, last, painter.input)
        next()
    }

    override fun next() {
        var idle = 0
        while (waiting.isEmpty() && !over) {
            // The encoder has to be emptied first: it takes no picture while
            // nobody fetches the last ones.
            val moved = collect() or decoding.feed() or draw()
            idle = if (moved) 0 else idle + 1
            if (idle > STUCK) throw PhoneError("io", "the video does not go on")
        }
        packet = waiting.removeFirstOrNull()
    }

    private fun draw(): Boolean {
        if (signalled) return false
        val shown = decoding.show { painter.paint((it - firstUs) * 1_000) }
        if (decoding.over) {
            encoder.signalEndOfInputStream()
            signalled = true
        }
        return shown
    }

    private fun collect(): Boolean {
        val index = encoder.dequeueOutputBuffer(info, if (signalled) WAIT_US else 0)
        if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) format = encoder.outputFormat
        if (index < 0) return false
        if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
            val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
            waiting += Packet(copy(encoder.getOutputBuffer(index)!!, info), info.presentationTimeUs, key)
        }
        over = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
        encoder.releaseOutputBuffer(index, false)
        return true
    }

    override fun close() {
        decoding.close()
        painter.close()
        encoder.release()
        surface.release()
    }

    companion object {
        /**
         * H.264 in its High profile: the one format that YouTube, Instagram and
         * TikTok all ask for and that every device plays. Pictures stay in their
         * order, or the file would need a hidden start that some apps ignore.
         */
        private fun encoder(look: Look): MediaCodec {
            val mime = MediaFormat.MIMETYPE_VIDEO_AVC
            val wanted = MediaFormat.createVideoFormat(mime, look.width, look.height)
            // Not every one takes every size, but Android's own does.
            val name = MediaCodecList(MediaCodecList.REGULAR_CODECS).findEncoderForFormat(wanted)
                ?: throw PhoneError("io", "no encoder for this size")
            val codec = MediaCodec.createByCodecName(name)
            val able = codec.codecInfo.getCapabilitiesForType(mime)
            val high = able.profileLevels.filter { it.profile == CodecProfileLevel.AVCProfileHigh }.maxOfOrNull { it.level }
            wanted.apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_BIT_RATE, able.videoCapabilities?.bitrateRange?.clamp(look.bitRate) ?: look.bitRate)
                setInteger(MediaFormat.KEY_FRAME_RATE, 30)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                setInteger(MediaFormat.KEY_PRIORITY, NO_HURRY)
                COLOURS.forEach { (key, value) -> setInteger(key, value) }
                if (high != null) {
                    setInteger(MediaFormat.KEY_PROFILE, CodecProfileLevel.AVCProfileHigh)
                    setInteger(MediaFormat.KEY_LEVEL, minOf(high, CodecProfileLevel.AVCLevel41))
                }
            }
            codec.configure(wanted, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            return codec
        }
    }
}

/** The picture [index] of a film as it will be in the video. */
internal fun drawnStill(film: FilmReader, index: Int, look: Look): Bitmap =
    Painter(look, film, null).use { painter ->
        Decoding(film, index, index, painter.input).use { decoding ->
            var painted = false
            var idle = 0
            while (!painted) {
                val moved = decoding.feed() or decoding.show { painter.paint(0); painted = true }
                idle = if (moved) 0 else idle + 1
                if (idle > STUCK || decoding.over && !painted) throw PhoneError("io", "a picture that cannot be read")
            }
            painter.still()
        }
    }
