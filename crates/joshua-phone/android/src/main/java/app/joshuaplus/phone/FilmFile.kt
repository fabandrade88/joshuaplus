package app.joshuaplus.phone

import android.util.Size
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.File
import java.io.FileOutputStream
import java.nio.ByteBuffer

/** Units of time in the file, per second. */
internal const val TIMESCALE = 90_000L
private const val PICTURE = TIMESCALE / 30

/** The next picture does not depend on others: the video can begin with it. */
internal const val KEY_PICTURE = 0x0200_0000
private const val OTHER_PICTURE = 0x0101_0000

/**
 * A film (H.264, no sound) that can be read at any moment, also after the app
 * was closed: Android's own `MediaMuxer` writes the index at the very end, and
 * a film without it is lost. This is an MP4 file in fragments (ISO 14496-12):
 * a header without pictures, and then, every half second, a small index
 * followed by the pictures it lists. [FilmReader] reads it.
 */
internal class FilmFile(to: File, private val size: Size, private val turned: Int) {
    private class Picture(val at: Long, val key: Boolean, val data: ByteArray)

    private val file = FileOutputStream(to)
    private val waiting = ArrayList<Picture>()
    private var firstUs: Long? = null
    private var fragments = 0

    var pictures = 0
        private set

    /** Those the camera should have delivered in between. */
    var leftOut = 0
        private set

    /** Both as MediaCodec gives them. */
    fun begin(sequence: ByteBuffer, picture: ByteBuffer) = file.write(header(units(sequence).first(), units(picture).first()))

    /** [atUs] counts from any beginning; the first picture is 0 in the file. */
    fun add(data: ByteBuffer, atUs: Long, key: Boolean) {
        val first = firstUs ?: atUs.also { firstUs = it }
        val at = (atUs - first) * TIMESCALE / 1_000_000
        waiting.lastOrNull()?.let { before ->
            leftOut += (((at - before.at + PICTURE / 2) / PICTURE).toInt() - 1).coerceAtLeast(0)
        }
        if (key && waiting.isNotEmpty()) writeWaiting(at)
        waiting += Picture(at, key, withLengths(units(data)))
        pictures++
    }

    fun close() = file.use { waiting.lastOrNull()?.let { last -> writeWaiting(last.at + PICTURE) } }

    /** [until] is when the picture after them comes. */
    private fun writeWaiting(until: Long) {
        val index = index(until, 0).size
        // The pictures begin after the index and the head of their own box.
        file.write(index(until, index + 8))
        file.write(ByteBuffer.allocate(8).putInt(8 + waiting.sumOf { it.data.size }).put("mdat".toByteArray()).array())
        waiting.forEach { file.write(it.data) }
        waiting.clear()
        fragments++
    }

    private fun index(until: Long, dataAt: Int) = box("moof") {
        write(box("mfhd") { ints(0, fragments + 1) })
        write(box("traf") {
            write(box("tfhd") { ints(0x02_0000, 1) }) // places count from the index
            write(box("tfdt") { ints(0x0100_0000); writeLong(waiting.first().at) })
            write(box("trun") {
                ints(0x000701, waiting.size, dataAt) // each with length, size and kind
                waiting.forEachIndexed { i, picture ->
                    val next = waiting.getOrNull(i + 1)?.at ?: until
                    ints((next - picture.at).toInt(), picture.data.size, if (picture.key) KEY_PICTURE else OTHER_PICTURE)
                }
            })
        })
    }

    // ── The header ──────────────────────────────────────────────────────────

    private fun header(sequence: ByteArray, picture: ByteArray): ByteArray {
        val type = box("ftyp") { writeBytes("iso5"); ints(512); writeBytes("iso5iso6mp41") }
        return type + box("moov") {
            write(box("mvhd") { ints(0, 0, 0, 1000, 0, 0x1_0000, 0x0100_0000, 0, 0); turn(0); ints(0, 0, 0, 0, 0, 0, 2) })
            write(box("trak") {
                write(box("tkhd") { ints(7, 0, 0, 1, 0, 0, 0, 0, 0, 0); turn(turned); ints(size.width shl 16, size.height shl 16) })
                write(box("mdia") {
                    write(box("mdhd") { ints(0, 0, 0, TIMESCALE.toInt(), 0, 0x55c4_0000) })
                    write(box("hdlr") { ints(0, 0); writeBytes("vide"); ints(0, 0, 0); writeByte(0) })
                    write(box("minf") {
                        write(box("vmhd") { ints(1, 0, 0) })
                        write(box("dinf") { write(box("dref") { ints(0, 1); write(box("url ") { ints(1) }) }) })
                        write(box("stbl") {
                            write(box("stsd") { ints(0, 1); write(format(sequence, picture)) })
                            write(box("stts") { ints(0, 0) })
                            write(box("stsc") { ints(0, 0) })
                            write(box("stsz") { ints(0, 0, 0) })
                            write(box("stco") { ints(0, 0) })
                        })
                    })
                })
            })
            write(box("mvex") { write(box("trex") { ints(0, 1, 1, 0, 0, 0) }) })
        }
    }

    private fun format(sequence: ByteArray, picture: ByteArray) = box("avc1") {
        ints(0, 1, 0, 0, 0, 0)
        writeShort(size.width)
        writeShort(size.height)
        ints(0x0048_0000, 0x0048_0000, 0) // 72 dots per inch, as always
        writeShort(1)
        write(ByteArray(32))
        writeShort(24)
        writeShort(-1)
        write(box("avcC") {
            write(byteArrayOf(1, sequence[1], sequence[2], sequence[3], -1, 0xe1.toByte()))
            writeShort(sequence.size)
            write(sequence)
            writeByte(1)
            writeShort(picture.size)
            write(picture)
            // High profile: 4:2:0 with 8 bits.
            if (sequence[1].toInt() >= 100) write(byteArrayOf(0xfd.toByte(), 0xf8.toByte(), 0xf8.toByte(), 0))
        })
    }

    /** How a player has to turn the picture, clockwise. */
    private fun DataOutputStream.turn(degrees: Int) {
        val one = 0x1_0000
        val (a, b, c, d) = when (degrees) {
            90 -> listOf(0, one, -one, 0)
            180 -> listOf(-one, 0, 0, -one)
            270 -> listOf(0, -one, one, 0)
            else -> listOf(one, 0, 0, one)
        }
        ints(a, b, 0, c, d, 0, 0, 0, 0x4000_0000)
    }
}

private fun DataOutputStream.ints(vararg values: Int) = values.forEach(::writeInt)

private fun box(name: String, fill: DataOutputStream.() -> Unit): ByteArray {
    val inside = ByteArrayOutputStream()
    DataOutputStream(inside).fill()
    return ByteBuffer.allocate(8 + inside.size()).putInt(8 + inside.size()).put(name.toByteArray())
        .put(inside.toByteArray()).array()
}

/** The parts of what the encoder delivers, each after 0, 0, 1. */
private fun units(data: ByteBuffer): List<ByteArray> {
    val bytes = ByteArray(data.remaining()).also(data.duplicate()::get)
    val units = ArrayList<ByteArray>()
    var start = -1
    var i = 0
    while (i + 2 < bytes.size) {
        if (bytes[i + 2] > 1) i += 3 // cannot be part of the mark
        else if (bytes[i].toInt() == 0 && bytes[i + 1].toInt() == 0 && bytes[i + 2].toInt() == 1) {
            if (start >= 0) units += unit(bytes, start, i)
            start = i + 3
            i = start
        } else i++
    }
    if (start >= 0) units += unit(bytes, start, bytes.size)
    return units
}

/** Without the zeros that can follow a part; it never ends with one itself. */
private fun unit(bytes: ByteArray, from: Int, to: Int): ByteArray {
    var end = to
    while (end > from && bytes[end - 1].toInt() == 0) end--
    return bytes.copyOfRange(from, end)
}

/** In a file, each part comes after its length instead of a mark. */
private fun withLengths(units: List<ByteArray>): ByteArray {
    val all = ByteBuffer.allocate(units.sumOf { 4 + it.size })
    units.forEach { all.putInt(it.size).put(it) }
    return all.array()
}
