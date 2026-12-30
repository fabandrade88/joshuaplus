// Joins a film with the sound of the song, without touching the pictures.
package app.joshuaplus.phone

import android.annotation.SuppressLint
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.nio.ByteBuffer

private const val PICTURE_US = 1_000_000L / 30
private const val AAC_BIT_RATE = 320_000
private const val AAC_FRAMES = 1024L

/** What Android's encoder needs to get going, if it does not say so (Android 10). */
private const val AAC_DELAY = 2048
private const val WAIT_US = 10_000L

/** One track of a file, piece by piece. */
private class Track(file: File, kind: String) : AutoCloseable {
    private val extractor = MediaExtractor()
    val format: MediaFormat

    init {
        extractor.setDataSource(file.path)
        val formats = (0 until extractor.trackCount).map(extractor::getTrackFormat)
        val index = formats.indexOfFirst { it.getString(MediaFormat.KEY_MIME).orEmpty().startsWith(kind) }
        if (index < 0) throw PhoneError("io", "a file without $kind")
        format = formats[index]
        extractor.selectTrack(index)
    }

    /** `null` at the end. */
    val timeUs: Long? get() = extractor.sampleTime.takeIf { it >= 0 }
    val isKey get() = extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0
    val size get() = extractor.sampleSize.toInt()

    /** How many bytes went into [data]. */
    @SuppressLint("WrongConstant") // Its flags for a key picture are the same.
    fun read(data: ByteBuffer): Int = extractor.readSampleData(data, 0)

    fun next() = extractor.advance()

    override fun close() = extractor.release()
}

internal object Video {
    /**
     * Where a video of the film can begin so that it shows the moment [at]
     * (the last key picture until then), and where the film ends. In seconds.
     */
    fun range(film: File, at: Double): Map<String, Double> = Track(film, "video/").use { track ->
        var from = 0L
        var last = 0L
        // A film in fragments has no list of its pictures: they pass by, which
        // takes a fraction of a second per minute.
        while (true) {
            val time = track.timeUs ?: break
            if (track.isKey && time <= at * 1e6) from = time
            last = time
            track.next()
        }
        mapOf("from" to from / 1e6, "to" to (last + PICTURE_US) / 1e6)
    }

    /**
     * Writes an MP4 file with the pictures of [film] from the key picture
     * [from] on, as they are, and all of [sound], which starts with them.
     */
    fun join(film: File, from: Double, sound: File, to: File) {
        val start = Math.round(from * 1e6)
        Track(film, "video/").use { pictures ->
            AacTrack(sound).use { music ->
                while ((pictures.timeUs ?: Long.MAX_VALUE) < start) pictures.next()
                if (pictures.timeUs == null) throw PhoneError("io", "nothing to join")
                val muxer = MediaMuxer(to.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
                try {
                    write(muxer, pictures, start, music)
                } finally {
                    muxer.release()
                }
            }
        }
    }

    private fun write(muxer: MediaMuxer, pictures: Track, start: Long, music: AacTrack) {
        val turned = pictures.format.getInteger(MediaFormat.KEY_ROTATION, 0)
        muxer.setOrientationHint(turned)
        val picturesTo = muxer.addTrack(pictures.format)
        val musicTo = muxer.addTrack(music.format)
        muxer.start()
        var data = ByteBuffer.allocateDirect(1 shl 20)
        val info = MediaCodec.BufferInfo()
        while (true) {
            val picture = pictures.timeUs?.minus(start)
            val packet = music.packet
            if (packet != null && (picture == null || packet.timeUs < picture)) {
                info.set(0, packet.data.remaining(), packet.timeUs, 0)
                muxer.writeSampleData(musicTo, packet.data, info)
                music.next()
            } else if (picture != null) {
                if (pictures.size > data.capacity()) data = ByteBuffer.allocateDirect(pictures.size)
                val flags = if (pictures.isKey) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                info.set(0, pictures.read(data), picture, flags)
                muxer.writeSampleData(picturesTo, data, info)
                pictures.next()
            } else break
        }
        muxer.stop()
    }
}

/** The sound of a WAV file as AAC, piece by piece. */
private class AacTrack(sound: File) : AutoCloseable {
    class Packet(val data: ByteBuffer, val timeUs: Long)

    private val source = Track(sound, "audio/")
    private val rate = source.format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
    private val channels = source.format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
    private val encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
    private val info = MediaCodec.BufferInfo()
    private var piece = ByteBuffer.allocateDirect(1 shl 16)
    private var framesIn = 0L
    private var packets = 0L
    private var delay = AAC_DELAY
    private var allIn = false
    private var allOut = false

    lateinit var format: MediaFormat
        private set

    /** The next one; `null` at the end. */
    var packet: Packet? = null
        private set

    init {
        val wanted = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, rate, channels)
        wanted.setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
        wanted.setInteger(MediaFormat.KEY_BIT_RATE, AAC_BIT_RATE)
        encoder.configure(wanted, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        encoder.start()
        next()
    }

    /**
     * The encoder puts a little silence before the sound. What lies before the
     * first picture is left out: the sound would come late by it.
     */
    fun next() {
        do {
            packet = fetch()
        } while ((packet?.timeUs ?: 0) < 0)
    }

    private fun fetch(): Packet? {
        while (!allOut) {
            if (!allIn) feed()
            val index = encoder.dequeueOutputBuffer(info, WAIT_US)
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) begin(encoder.outputFormat)
            if (index < 0) continue
            val data = ByteBuffer.allocateDirect(info.size)
            encoder.getOutputBuffer(index)?.let { data.put(it.position(info.offset).limit(info.offset + info.size) as ByteBuffer) }
            data.flip()
            encoder.releaseOutputBuffer(index, false)
            allOut = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
            if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) continue
            val frames = packets++ * AAC_FRAMES - delay
            // The rest after the end of the sound is silence.
            if (info.size > 0 && (!allIn || frames < framesIn)) return Packet(data, frames * 1_000_000 / rate)
        }
        return null
    }

    private fun begin(found: MediaFormat) {
        delay = found.getInteger("encoder-delay", AAC_DELAY)
        // Without the delay, which is taken care of here.
        format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, rate, channels)
        format.setByteBuffer("csd-0", found.getByteBuffer("csd-0"))
        format.setInteger(MediaFormat.KEY_BIT_RATE, AAC_BIT_RATE)
    }

    private fun feed() {
        val index = encoder.dequeueInputBuffer(0)
        if (index < 0) return
        val into = encoder.getInputBuffer(index)!!
        if (!piece.hasRemaining() || framesIn == 0L) refill()
        val time = framesIn * 1_000_000 / rate
        val bytes = minOf(into.remaining(), piece.remaining())
        val part = piece.duplicate()
        part.limit(part.position() + bytes)
        into.put(part)
        piece.position(piece.position() + bytes)
        framesIn += bytes / (2 * channels)
        allIn = bytes == 0
        encoder.queueInputBuffer(index, 0, bytes, time, if (allIn) MediaCodec.BUFFER_FLAG_END_OF_STREAM else 0)
    }

    private fun refill() {
        if (source.size > piece.capacity()) piece = ByteBuffer.allocateDirect(source.size)
        piece.clear()
        val bytes = source.read(piece)
        piece.position(0).limit(maxOf(bytes, 0))
        source.next()
    }

    override fun close() {
        encoder.release()
        source.close()
    }
}
