package app.joshuaplus.phone

import android.media.MediaFormat
import android.util.Size
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer

private const val MICROS = 1_000_000L

/**
 * Reads what [FilmFile] wrote, also if the app was closed in the middle of it.
 * Android's `MediaExtractor` can do that as well, but it finds no place in a
 * file made of fragments: it passes every picture until there, which takes
 * seconds in a long film.
 */
internal class FilmReader(film: File) : AutoCloseable {
    /** In microseconds from the first picture; [place] is its place in the file. */
    class Picture(val timeUs: Long, val key: Boolean, val place: Long, val bytes: Int)

    private class Box(val name: String, val from: Long, val to: Long)

    private val file = RandomAccessFile(film, "r")

    /** In the order in which they were taken. There is at least one. */
    val pictures = ArrayList<Picture>()

    /** When the last picture is over. */
    var endUs = 0L
        private set

    /** The pictures as they are in the file. They are to be shown [turned] clockwise. */
    val size: Size
    val turned: Int
    private val sequenceSet: ByteBuffer
    private val pictureSet: ByteBuffer

    init {
        try {
            val track = inside(whole(), "moov", "trak")
            turned = turned(inside(track, "tkhd"))
            val entry = inside(track, "mdia", "minf", "stbl", "stsd").from + 16
            size = Size(at(entry + 24).readUnsignedShort(), file.readUnsignedShort())
            // Version, profile and the like, then a list with one of each.
            at(inside(Box("avc1", entry + 78, entry - 8 + int(entry - 8)), "avcC").from + 6)
            sequenceSet = marked(file.readUnsignedShort())
            file.readByte()
            pictureSet = marked(file.readUnsignedShort())
            readFragments()
            if (pictures.isEmpty()) throw PhoneError("io", "an empty film")
        } catch (e: Exception) {
            file.close()
            throw e
        }
    }

    /** As it is shown. */
    val shown: Size get() = if (turned % 180 == 0) size else Size(size.height, size.width)

    val format: MediaFormat
        get() = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height).apply {
            setByteBuffer("csd-0", sequenceSet.duplicate())
            setByteBuffer("csd-1", pictureSet.duplicate())
            setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, pictures.maxOf { it.bytes })
        }

    /** The last picture that was taken until [timeUs], or the first one. */
    fun pictureAt(timeUs: Long): Int {
        val found = pictures.binarySearchBy(timeUs) { it.timeUs }
        return maxOf(if (found >= 0) found else -found - 2, 0)
    }

    /** Decoding can only begin there. */
    fun keyBefore(index: Int): Int = (index downTo 0).first { pictures[it].key || it == 0 }

    /** The data of a picture, as Android's decoders and `MediaMuxer` take it. */
    fun read(picture: Picture, into: ByteBuffer) {
        val bytes = ByteArray(picture.bytes)
        at(picture.place).readFully(bytes)
        // Its parts come after their length in a file, and after a mark, which
        // is as long, everywhere else.
        val data = ByteBuffer.wrap(bytes)
        var part = 0
        while (part + 4 <= bytes.size) {
            val length = data.getInt(part)
            if (length < 0 || length > bytes.size - part - 4) throw PhoneError("io", "a damaged picture")
            data.putInt(part, 1)
            part += 4 + length
        }
        into.clear()
        into.put(bytes).flip()
    }

    override fun close() = file.close()

    /** What was not finished when the app was closed is left out. */
    private fun readFragments() {
        var index: Box? = null
        for (box in boxes(whole())) {
            if (box.name == "mdat") index?.let { list(it, box) }
            index = box.takeIf { it.name == "moof" }
        }
    }

    private fun list(index: Box, data: Box) {
        val track = inside(index, "traf")
        var time = at(inside(track, "tfdt").from + 4).readLong()
        val list = inside(track, "trun")
        val count = int(list.from + 4)
        val rows = ByteBuffer.wrap(bytes(list.from + 12, minOf(12L * count, list.to - list.from - 12)))
        var place = data.from
        while (rows.remaining() >= 12) {
            val (lasts, bytes, kind) = listOf(rows.int, rows.int, rows.int)
            if (bytes < 0 || place + bytes > data.to) throw PhoneError("io", "a damaged film")
            pictures += Picture(micros(time), kind == KEY_PICTURE, place, bytes)
            place += bytes
            time += lasts
            endUs = micros(time)
        }
    }

    private fun micros(time: Long) = (time * MICROS + TIMESCALE / 2) / TIMESCALE

    private fun turned(header: Box): Int {
        val (across, down) = int(header.from + 40) to int(header.from + 44)
        return if (across > 0) 0 else if (down > 0) 90 else if (across < 0) 180 else 270
    }

    /** What describes the pictures, after a mark. */
    private fun marked(bytes: Int): ByteBuffer {
        val data = ByteArray(bytes).also(file::readFully)
        return ByteBuffer.allocate(4 + bytes).putInt(1).put(data).apply { flip() }
    }

    // ── Boxes ───────────────────────────────────────────────────────────────

    private fun whole() = Box("", 0, file.length())

    /** The complete ones, one after the other. */
    private fun boxes(parent: Box) = sequence {
        var place = parent.from
        while (place + 8 <= parent.to) {
            val end = place + int(place)
            val name = String(bytes(place + 4, 4), Charsets.ISO_8859_1)
            if (end < place + 8 || end > parent.to) break
            yield(Box(name, place + 8, end))
            place = end
        }
    }

    private fun inside(parent: Box, vararg path: String): Box = path.fold(parent) { box, name ->
        boxes(box).find { it.name == name } ?: throw PhoneError("io", "a film without $name")
    }

    private fun at(place: Long) = file.apply { seek(place) }

    private fun int(place: Long) = at(place).readInt()

    private fun bytes(from: Long, count: Number) = ByteArray(count.toInt()).also { at(from).readFully(it) }
}
