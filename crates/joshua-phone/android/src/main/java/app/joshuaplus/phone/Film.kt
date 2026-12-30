package app.joshuaplus.phone

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Handler
import android.os.SystemClock
import android.util.Size
import android.view.Surface
import java.io.File

/** About 90 MB per minute, what a phone's own camera uses for this picture. */
private const val BIT_RATE = 12_000_000
private const val FIRST_WITHIN_MS = 3_000L
private const val LAST_WITHIN_MS = 2_000L

/**
 * One film: what the camera paints on [surface] is compressed and written to a
 * file, without sound. It is H.264, which every Android phone can write and
 * every app can read. Everything here happens on [queue]; [broken] is called if
 * nothing more can be written, for example on a full disk.
 */
internal class Film(size: Size, private val queue: Handler, private val broken: () -> Unit) : MediaCodec.Callback() {
    private val size = size
    private val encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    val surface: Surface

    private var file: FilmFile? = null
    private var first: ((Result<Double>) -> Unit)? = null
    private var last: (() -> Unit)? = null
    private var over = false

    init {
        encoder.setCallback(this, queue)
        encoder.configure(format(), null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        surface = encoder.createInputSurface()
    }

    private fun format() = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height).apply {
        setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
        setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE)
        setInteger(MediaFormat.KEY_FRAME_RATE, 30)
        // The joined video can only begin at a key picture: with one every
        // half second, it begins just before the song.
        setFloat(MediaFormat.KEY_I_FRAME_INTERVAL, 0.5f)
        setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
    }

    /**
     * Writes from the next picture on, and answers with its time on the clock
     * of `System.nanoTime`. The camera has to be pointed at [surface] next.
     */
    fun begin(to: File, turned: Int, answer: (Result<Double>) -> Unit) {
        file = FilmFile(to, size, turned)
        first = answer
        encoder.start()
        queue.postDelayed({
            first?.invoke(Result.failure(PhoneError("unavailable", "the camera delivers no picture")))
            first = null
        }, FIRST_WITHIN_MS)
    }

    /** Writes what is still in the encoder. What was written before an error counts too. */
    fun finish(answer: (Result<Map<String, Int>>) -> Unit) {
        val count = {
            val film = file
            answer(runCatching {
                if (film == null || film.pictures == 0) throw PhoneError("io", "an empty film")
                mapOf("pictures" to film.pictures, "leftOut" to film.leftOut)
            })
        }
        if (over) return count()
        last = count
        runCatching(encoder::signalEndOfInputStream).onFailure { end() }
        queue.postDelayed(::end, LAST_WITHIN_MS)
    }

    /** It is not needed any more, whether it was used or not. */
    fun release() {
        first = null
        end()
    }

    private fun end() {
        if (over) return
        over = true
        runCatching { file?.close() }
        encoder.release()
        surface.release()
        last?.invoke()
        last = null
    }

    private fun fail() {
        if (over) return
        end()
        broken()
    }

    // ── What the encoder delivers ───────────────────────────────────────────

    override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = trying {
        val (sequence, picture) = listOf("csd-0", "csd-1").map(format::getByteBuffer)
        file?.begin(sequence!!, picture!!)
    }

    override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) = trying {
        val isPicture = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0 && info.size > 0
        if (isPicture) {
            val data = codec.getOutputBuffer(index)!!
            data.position(info.offset).limit(info.offset + info.size)
            file?.add(data, info.presentationTimeUs, info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0)
        }
        codec.releaseOutputBuffer(index, false)
        if (isPicture) {
            first?.invoke(Result.success(onOurClock(info.presentationTimeUs)))
            first = null
        }
        if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) end()
    }

    override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit

    override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) = fail()

    private fun trying(work: () -> Unit) {
        if (over) return // it was already on its way
        runCatching(work).onFailure { fail() }
    }

    /**
     * Cameras count with the clock of `System.nanoTime` or with one that also
     * runs while the phone sleeps. Android converts the time for an encoder,
     * but not on every phone: the clock that fits is the one that is close.
     */
    private fun onOurClock(us: Long): Double {
        val ours = System.nanoTime() / 1_000
        val withSleep = SystemClock.elapsedRealtimeNanos() / 1_000
        val converted = if (Math.abs(ours - us) <= Math.abs(withSleep - us)) us else us - (withSleep - ours)
        return converted / 1e6
    }
}
