// The song's mix as AAC: a small file to share, or the sound of a video.
package app.joshuaplus.phone

import android.annotation.SuppressLint
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import java.io.File
import java.nio.ByteBuffer

private const val AAC_BIT_RATE = 320_000
private const val AAC_FRAMES = 1024L

/** What Android's encoder needs to get going, if it does not say so (Android 10). */
private const val AAC_DELAY = 2048
private const val WAIT_US = 10_000L

internal object SoundFile {
    /** Writes the sound of a WAV file to an M4A file. After an error there is none. [progress] goes from 0 to 1. */
    fun encode(from: File, to: File, progress: (Double) -> Unit) = try {
        SongSound(from, lead = true).use { sound ->
            Video.write(to, 0, listOf(sound), Stop()) { progress(it.toDouble() / maxOf(sound.lengthUs, 1)) }
        }
    } catch (e: Exception) {
        to.delete()
        throw e
    }
}

/**
 * The sound of a WAV file as AAC. The encoder puts a little silence before it.
 * With [lead], the last piece of that silence stays (21 ms), because a player
 * needs it to play the very first sound undamaged. Without it the sound
 * starts exactly at 0.
 */
internal class SongSound(file: File, lead: Boolean = false) : Packets {
    private val source = MediaExtractor()
    private val rate: Int
    private val channels: Int
    private val encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
    private val info = MediaCodec.BufferInfo()
    private var piece = ByteBuffer.allocateDirect(1 shl 16)
    private var framesIn = 0L
    private var packets = 0L
    private var delay = AAC_DELAY
    private val shift = if (lead) AAC_FRAMES else 0
    private var allIn = false
    private var allOut = false

    val lengthUs: Long

    override lateinit var format: MediaFormat
        private set
    override var packet: Packet? = null
        private set

    init {
        source.setDataSource(file.path)
        if (source.trackCount == 0) throw PhoneError("io", "a file without sound")
        source.selectTrack(0)
        val found = source.getTrackFormat(0)
        rate = found.getInteger(MediaFormat.KEY_SAMPLE_RATE)
        channels = found.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
        lengthUs = found.getLong(MediaFormat.KEY_DURATION)
        val wanted = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, rate, channels)
        wanted.setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
        wanted.setInteger(MediaFormat.KEY_BIT_RATE, AAC_BIT_RATE)
        encoder.configure(wanted, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        encoder.start()
        piece.limit(0)
        next()
    }

    override fun next() {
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
            val data = copy(encoder.getOutputBuffer(index)!!, info)
            encoder.releaseOutputBuffer(index, false)
            allOut = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
            if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) continue
            val frames = packets++ * AAC_FRAMES - delay
            // The rest after the end of the sound is silence.
            if (info.size > 0 && (!allIn || frames < framesIn)) {
                return Packet(data, (frames + shift) * 1_000_000 / rate, true)
            }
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
        if (!piece.hasRemaining()) refill()
        val time = framesIn * 1_000_000 / rate
        val bytes = minOf(into.remaining(), piece.remaining())
        into.put(piece.duplicate().apply { limit(position() + bytes) })
        piece.position(piece.position() + bytes)
        framesIn += bytes / (2 * channels)
        allIn = bytes == 0
        encoder.queueInputBuffer(index, 0, bytes, time, if (allIn) MediaCodec.BUFFER_FLAG_END_OF_STREAM else 0)
    }

    @SuppressLint("WrongConstant") // Nothing but the size is read.
    private fun refill() {
        if (source.sampleSize > piece.capacity()) piece = ByteBuffer.allocateDirect(source.sampleSize.toInt())
        piece.clear()
        val bytes = source.readSampleData(piece, 0)
        piece.position(0).limit(maxOf(bytes, 0))
        source.advance()
    }

    override fun close() {
        encoder.release()
        source.release()
    }
}
