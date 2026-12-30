// What is drawn on the pictures of a film. Where everything goes is decided in
// Rust (`joshua_core::video_edit`), in pixels from the top left.
package app.joshuaplus.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.fonts.FontStyle
import android.text.TextPaint
import android.text.TextUtils
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withClip
import app.tauri.annotation.InvokeArg
import java.io.File
import java.io.IOException

/** The bar above the texts. */
private val AMBER = Color.rgb(255, 176, 0)
private const val COVER_PIXELS = 1024

/** A long line gets smaller, down to this, before it is cut. */
private const val SMALLEST = 0.75f

@InvokeArg
internal class Look {
    var crop = Area()
    var width = 0
    var height = 0
    var bitRate = 0
    var overlay: Overlay? = null
}

@InvokeArg
internal class Area {
    var x = 0f
    var y = 0f
    var width = 0f
    var height = 0f

    val rect get() = RectF(x, y, x + width, y + height)
}

@InvokeArg
internal class Shade {
    var at = 0f
    var alpha = 0f
}

@InvokeArg
internal class Overlay {
    var shade = emptyArray<Shade>()
    var cover: Cover? = null
    var bar: Area? = null
    var lines = emptyArray<Line>()

    fun drawn(width: Int, height: Int): Bitmap {
        val picture = createBitmap(width, height)
        val canvas = Canvas(picture)
        darken(canvas)
        cover?.draw(canvas)
        bar?.let { canvas.drawRect(it.rect, Paint().apply { color = AMBER }) }
        lines.forEach { it.draw(canvas) }
        return picture
    }

    private fun darken(canvas: Canvas) {
        if (shade.size < 2) return
        val colours = IntArray(shade.size) { black(shade[it].alpha) }
        val places = FloatArray(shade.size) { shade[it].at }
        val down = LinearGradient(0f, 0f, 0f, canvas.height.toFloat(), colours, places, Shader.TileMode.CLAMP)
        canvas.drawPaint(Paint().apply { shader = down })
    }
}

@InvokeArg
internal class Cover {
    var path = ""
    var area = Area()
    var radius = 0f

    /** Without it if the file is no picture. */
    fun draw(canvas: Canvas) {
        val image = image() ?: return
        val place = area.rect
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        paint.setShadowLayer(2 * radius, 0f, 0f, black(0.4f))
        canvas.drawRoundRect(place, radius, radius, paint)
        paint.clearShadowLayer()
        // The middle of a cover that is not square.
        val scale = maxOf(place.width() / image.width, place.height() / image.height)
        val (w, h) = image.width * scale / 2 to image.height * scale / 2
        val (x, y) = place.centerX() to place.centerY()
        canvas.withClip(Path().apply { addRoundRect(place, radius, radius, Path.Direction.CW) }) {
            drawBitmap(image, null, RectF(x - w, y - h, x + w, y + h), paint)
        }
    }

    private fun image(): Bitmap? = try {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(File(path))) { decoder, info, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            decoder.setTargetSampleSize(maxOf(1, maxOf(info.size.width, info.size.height) / COVER_PIXELS))
        }
    } catch (_: IOException) {
        null
    }
}

@InvokeArg
internal class Line {
    var text = ""
    var x = 0f
    var baseline = 0f
    var width = 0f
    var size = 0f
    var alpha = 1f
    var bold = false

    /** Android puts every script in its order and finds letters and emoji. */
    fun draw(canvas: Canvas) {
        val paint = TextPaint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG)
        val weight = if (bold) FontStyle.FONT_WEIGHT_SEMI_BOLD else FontStyle.FONT_WEIGHT_NORMAL
        paint.typeface = Typeface.create(Typeface.DEFAULT, weight, false)
        paint.color = Color.argb(alpha, 1f, 1f, 1f)
        paint.textSize = size
        val wide = paint.measureText(text)
        if (wide > width) paint.textSize = maxOf(size * SMALLEST, size * width / wide)
        val shown = TextUtils.ellipsize(text, paint, width, TextUtils.TruncateAt.END)
        // Letters may carry any number of marks above and below them.
        canvas.withClip(x, baseline - 1.5f * size, x + width, baseline + size) {
            drawText(shown, 0, shown.length, x, baseline, paint)
        }
    }
}

private fun black(alpha: Float) = Color.argb(alpha, 0f, 0f, 0f)
