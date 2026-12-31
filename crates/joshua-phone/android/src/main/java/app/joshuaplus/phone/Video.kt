// Makes the video to share: the pictures of a film, as they are or drawn anew,
// and the sound of the song.
package app.joshuaplus.phone

import android.graphics.Bitmap
import android.media.MediaCodec
import android.media.MediaFormat
import android.media.MediaMuxer
import androidx.core.graphics.scale
import app.tauri.annotation.InvokeArg
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import kotlin.math.roundToInt

private const val JPEG_QUALITY = 80

/** Rounding must not cost the picture at the start, nor add one at the end. */
private const val TOLERANCE_US = 5_000L

/** What a video is made of. */
@InvokeArg
internal class Parts {
    var film = ""

    /** The part of the film, in seconds. It begins where [Video.range] says. */
    var from = 0.0
    var to = 0.0

    /** A WAV file that starts with the first picture and is as long as the part. */
    var sound = ""

    /** How to draw the pictures; without it they are copied as they are. */
    var look: Look? = null
}

/** Ends the making of a video from another thread. */
internal class Stop {
    @Volatile
    private var asked = false

    fun now() {
        asked = true
    }

    fun check() {
        if (asked) throw PhoneError("cancelled", "cancelled")
    }
}

internal class Packet(val data: ByteBuffer, val timeUs: Long, val key: Boolean)

/** A track of the video, piece by piece. */
internal interface Packets : AutoCloseable {
    val format: MediaFormat

    /** The next one; `null` at the end. */
    val packet: Packet?

    fun next()
}

internal fun copy(data: ByteBuffer, info: MediaCodec.BufferInfo): ByteBuffer {
    data.position(info.offset).limit(info.offset + info.size)
    return ByteBuffer.allocateDirect(info.size).put(data).apply { flip() }
}

internal object Video {
    fun shape(film: File) = FilmReader(film).use {
        mapOf("width" to it.shown.width, "height" to it.shown.height, "secs" to it.endUs / 1e6)
    }

    /**
     * Where a video of the film can begin so that it shows the moment [at],
     * and where the film ends. That is the last picture until then, or the
     * last key picture if they are to be [copied].
     */
    fun range(film: File, at: Double, copied: Boolean) = FilmReader(film).use {
        val shown = it.pictureAt(micros(at))
        val from = it.pictures[if (copied) it.keyBefore(shown) else shown].timeUs
        mapOf("from" to from / 1e6, "to" to it.endUs / 1e6)
    }

    /** What a video shows at [at] seconds of the film, as a JPEG file with [side] pixels at most. */
    fun still(film: File, at: Double, look: Look?, side: Int): ByteArray = FilmReader(film).use {
        val size = it.shown
        val asFilmed = Look().apply {
            width = size.width
            height = size.height
            crop.width = size.width.toFloat()
            crop.height = size.height.toFloat()
        }
        val picture = drawnStill(it, it.pictureAt(micros(at)), look ?: asFilmed)
        val scale = minOf(1.0, side.toDouble() / maxOf(picture.width, picture.height))
        val (w, h) = (picture.width * scale).roundToInt() to (picture.height * scale).roundToInt()
        val jpeg = ByteArrayOutputStream()
        picture.scale(w, h).compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, jpeg)
        jpeg.toByteArray()
    }

    /**
     * Writes an MP4 file. After an error, or once [stop] was asked for, there
     * is none. [progress] goes from 0 to 1.
     */
    fun make(parts: Parts, to: File, stop: Stop, progress: (Double) -> Unit) = try {
        FilmReader(File(parts.film)).use { film ->
            val first = film.pictureAt(micros(parts.from) + TOLERANCE_US)
            val last = maxOf(film.pictureAt(micros(parts.to) - TOLERANCE_US), first)
            val pictures = parts.look?.let { DrawnPictures(film, first, last, it) } ?: CopiedPictures(film, first, last)
            pictures.use {
                SongSound(File(parts.sound)).use { sound ->
                    val turned = if (parts.look == null) film.turned else 0
                    val lastUs = film.pictures[last].timeUs - film.pictures[first].timeUs
                    write(to, turned, listOf(pictures, sound), stop) { progress(it.toDouble() / maxOf(lastUs, 1)) }
                }
            }
        }
    } catch (e: Exception) {
        to.delete()
        // The reason to stop comes first: what fails after it only follows.
        stop.check()
        // Android gave the encoder to another app: worth another try.
        val taken = (e as? MediaCodec.CodecException)?.errorCode == MediaCodec.CodecException.ERROR_RECLAIMED
        throw if (taken) PhoneError("interrupted", "another app needed the encoder") else e
    }

    /** Writes the tracks side by side. [reached] is told how far the first one is, in microseconds. */
    fun write(to: File, turned: Int, parts: List<Packets>, stop: Stop, reached: (Long) -> Unit) {
        val muxer = MediaMuxer(to.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        try {
            muxer.setOrientationHint(turned)
            val tracks = parts.map { it to muxer.addTrack(it.format) }
            val info = MediaCodec.BufferInfo()
            muxer.start()
            while (true) {
                stop.check()
                // Whichever comes first, so that they lie next to each other.
                val (track, number) = tracks.filter { it.first.packet != null }.minByOrNull { it.first.packet!!.timeUs } ?: break
                val packet = track.packet ?: break
                info.set(0, packet.data.remaining(), packet.timeUs, if (packet.key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                muxer.writeSampleData(number, packet.data, info)
                if (track === parts.first()) reached(packet.timeUs)
                track.next()
            }
            muxer.stop()
        } finally {
            muxer.release()
        }
    }

    private fun micros(seconds: Double) = Math.round(seconds * 1e6)
}

/** The pictures from [first] to [last] of a film as they are, from 0 on. The first is a key picture. */
private class CopiedPictures(private val film: FilmReader, first: Int, private val last: Int) : Packets {
    private var index = first - 1
    private val firstUs = film.pictures[first].timeUs
    private val data = ByteBuffer.allocateDirect(film.pictures.maxOf { it.bytes })

    override val format get() = film.format
    override var packet: Packet? = null
        private set

    init {
        if (!film.pictures[first].key) throw PhoneError("io", "a copy cannot begin there")
        next()
    }

    override fun next() {
        index++
        packet = film.pictures.getOrNull(index).takeIf { index <= last }?.let {
            film.read(it, data)
            Packet(data, it.timeUs - firstUs, it.key)
        }
    }

    override fun close() = Unit
}
