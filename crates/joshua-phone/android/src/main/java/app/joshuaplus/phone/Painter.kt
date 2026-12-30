// Draws the pictures of a film with the graphics chip, as the user wants them
// in the video ([Look]).
package app.joshuaplus.phone

import android.graphics.Bitmap
import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.opengl.GLUtils
import android.opengl.Matrix
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import androidx.core.graphics.createBitmap
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit

/** A surface with it can be the input of an encoder (`EGL_ANDROID_recordable`). */
private const val EGL_RECORDABLE = 0x3142
private const val PICTURE_WITHIN_S = 5L
private val CORNERS = floatArrayOf(0f, 0f, 1f, 0f, 0f, 1f, 1f, 1f)

private const val PLACES = """
attribute vec2 corner; // from the top left
uniform vec4 crop;
uniform float up;
varying vec2 filmed;
varying vec2 drawn;
void main() {
  filmed = crop.xy + corner * crop.zw;
  drawn = corner;
  gl_Position = vec4(corner.x * 2.0 - 1.0, up * (1.0 - corner.y * 2.0), 0.0, 1.0);
}"""

/**
 * Nine looks at the film give the 16 pixels around a place, weighed with the
 * curve of Catmull and Rom: a part that is enlarged stays sharp, and one that
 * is not comes out as it was. The chip's own way to enlarge is blurred.
 * Nothing converts the colours.
 */
private const val COLOURS = """
#extension GL_OES_EGL_image_external : require
precision highp float;
uniform samplerExternalOES film;
uniform sampler2D overlay;
uniform mat4 place; // of a pixel, in the film's texture
uniform vec4 edges;
varying vec2 filmed;
varying vec2 drawn;
vec3 look(float x, float y) {
  vec2 at = clamp(vec2(x, y), edges.xy, edges.zw);
  return texture2D(film, (place * vec4(at, 0.0, 1.0)).xy).rgb;
}
void main() {
  vec2 middle = floor(filmed - 0.5) + 0.5;
  vec2 f = filmed - middle;
  vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
  vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
  vec2 w3 = f * f * (-0.5 + 0.5 * f);
  vec2 w = w1 + w2;
  vec2 a = middle - 1.0;
  vec2 b = middle + w2 / w;
  vec2 c = middle + 2.0;
  vec3 colour =
    (look(a.x, a.y) * w0.x + look(b.x, a.y) * w.x + look(c.x, a.y) * w3.x) * w0.y +
    (look(a.x, b.y) * w0.x + look(b.x, b.y) * w.x + look(c.x, b.y) * w3.x) * w.y +
    (look(a.x, c.y) * w0.x + look(b.x, c.y) * w.x + look(c.x, c.y) * w3.x) * w3.y;
  vec4 above = texture2D(overlay, drawn);
  gl_FragColor = vec4(clamp(colour, 0.0, 1.0) * (1.0 - above.a) + above.rgb, 1.0);
}"""

/**
 * Draws what a decoder shows on [input], either on [onto] (the input of an
 * encoder) or for [still]. All of it on the thread that made it.
 */
internal class Painter(private val look: Look, film: FilmReader, onto: Surface?) : AutoCloseable {
    private val display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
    private val context: EGLContext
    private val canvas: EGLSurface
    private val listener = HandlerThread("joshua-pictures").apply { start() }
    private val arrived = Semaphore(0)
    private val texture: SurfaceTexture
    private val matrix = FloatArray(16)
    private val toTexture = FloatArray(16)
    private val ofPixel = ofPixel(film)
    private val place: Int

    /** The chip reads them for every picture, so they have to stay in memory. */
    private val corners = ByteBuffer.allocateDirect(4 * CORNERS.size).order(ByteOrder.nativeOrder())
        .asFloatBuffer().apply { put(CORNERS).flip() }
    val input: Surface

    init {
        EGL14.eglInitialize(display, null, 0, null, 0)
        val config = config()
        val version = intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE)
        context = EGL14.eglCreateContext(display, config, EGL14.EGL_NO_CONTEXT, version, 0)
        val size = intArrayOf(EGL14.EGL_WIDTH, look.width, EGL14.EGL_HEIGHT, look.height, EGL14.EGL_NONE)
        canvas = if (onto == null) EGL14.eglCreatePbufferSurface(display, config, size, 0)
        else EGL14.eglCreateWindowSurface(display, config, onto, intArrayOf(EGL14.EGL_NONE), 0)
        if (!EGL14.eglMakeCurrent(display, canvas, canvas, context)) throw failed()

        val program = program()
        GLES20.glUseProgram(program)
        val textures = IntArray(2).also { GLES20.glGenTextures(2, it, 0) }
        texture = SurfaceTexture(textures[0])
        texture.setOnFrameAvailableListener({ arrived.release() }, Handler(listener.looper))
        input = Surface(texture)
        place = GLES20.glGetUniformLocation(program, "place")
        describe(program, onto != null)
        coverWith(textures[1], look.overlay)
        GLES20.glViewport(0, 0, look.width, look.height)
        if (GLES20.glGetError() != GLES20.GL_NO_ERROR) throw failed()
    }

    /** Draws the picture the decoder has just shown. [atNs] is its time in the video. */
    fun paint(atNs: Long) {
        // It takes a moment on its way.
        if (!arrived.tryAcquire(PICTURE_WITHIN_S, TimeUnit.SECONDS)) throw PhoneError("io", "a picture got lost")
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        texture.updateTexImage()
        texture.getTransformMatrix(toTexture)
        Matrix.multiplyMM(matrix, 0, toTexture, 0, ofPixel, 0)
        GLES20.glUniformMatrix4fv(place, 1, false, matrix, 0)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        EGLExt.eglPresentationTimeANDROID(display, canvas, atNs)
        if (!EGL14.eglSwapBuffers(display, canvas)) throw failed()
    }

    /** What was painted last, for a painter without a surface. */
    fun still(): Bitmap {
        val pixels = ByteBuffer.allocateDirect(look.width * look.height * 4).order(ByteOrder.nativeOrder())
        GLES20.glReadPixels(0, 0, look.width, look.height, GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, pixels)
        return createBitmap(look.width, look.height).apply { copyPixelsFromBuffer(pixels) }
    }

    override fun close() {
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        EGL14.eglDestroySurface(display, canvas)
        EGL14.eglDestroyContext(display, context)
        EGL14.eglReleaseThread()
        input.release()
        texture.release()
        listener.quitSafely()
    }

    // ── Getting ready ───────────────────────────────────────────────────────

    private fun config(): EGLConfig {
        val wanted = intArrayOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
            EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT or EGL14.EGL_PBUFFER_BIT,
            EGL_RECORDABLE, 1, EGL14.EGL_NONE,
        )
        val found = arrayOfNulls<EGLConfig>(1)
        EGL14.eglChooseConfig(display, wanted, 0, found, 0, 1, IntArray(1), 0)
        return found[0] ?: throw failed()
    }

    private fun program(): Int {
        val program = GLES20.glCreateProgram()
        for ((kind, text) in listOf(GLES20.GL_VERTEX_SHADER to PLACES, GLES20.GL_FRAGMENT_SHADER to COLOURS)) {
            val shader = GLES20.glCreateShader(kind)
            GLES20.glShaderSource(shader, text.trim())
            GLES20.glCompileShader(shader)
            GLES20.glAttachShader(program, shader)
        }
        GLES20.glLinkProgram(program)
        val linked = IntArray(1)
        GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, linked, 0)
        if (linked[0] == 0) throw PhoneError("io", "no way to draw: ${GLES20.glGetProgramInfoLog(program)}")
        return program
    }

    private fun describe(program: Int, upwards: Boolean) {
        fun of(name: String) = GLES20.glGetUniformLocation(program, name)
        val crop = look.crop
        // A part of the same size is not enlarged: from pixel to pixel.
        val same = crop.width == look.width.toFloat() && crop.height == look.height.toFloat()
        val x = if (same) Math.round(crop.x).toFloat() else crop.x
        val y = if (same) Math.round(crop.y).toFloat() else crop.y
        GLES20.glUniform4f(of("crop"), x, y, crop.width, crop.height)
        GLES20.glUniform4f(of("edges"), x + 0.5f, y + 0.5f, x + crop.width - 0.5f, y + crop.height - 0.5f)
        // The chip counts from the bottom, and so does a surface; a bitmap does not.
        GLES20.glUniform1f(of("up"), if (upwards) 1f else -1f)
        GLES20.glUniform1i(of("film"), 0)
        GLES20.glUniform1i(of("overlay"), 1)
        val corner = GLES20.glGetAttribLocation(program, "corner")
        GLES20.glEnableVertexAttribArray(corner)
        GLES20.glVertexAttribPointer(corner, 2, GLES20.GL_FLOAT, false, 0, corners)
    }

    /** The same on every picture, so it is drawn once. */
    private fun coverWith(name: Int, overlay: Overlay?) {
        val picture = overlay?.drawn(look.width, look.height) ?: createBitmap(1, 1)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE1)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, name)
        val ways = listOf(
            GLES20.GL_TEXTURE_MIN_FILTER to GLES20.GL_LINEAR, GLES20.GL_TEXTURE_MAG_FILTER to GLES20.GL_LINEAR,
            GLES20.GL_TEXTURE_WRAP_S to GLES20.GL_CLAMP_TO_EDGE, GLES20.GL_TEXTURE_WRAP_T to GLES20.GL_CLAMP_TO_EDGE,
        )
        ways.forEach { (what, how) -> GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, what, how) }
        GLUtils.texImage2D(GLES20.GL_TEXTURE_2D, 0, picture, 0)
        picture.recycle()
    }

    private fun failed() = PhoneError("io", "the graphics chip refused: ${EGL14.eglGetError()}, ${GLES20.glGetError()}")

    companion object {
        /**
         * From a pixel of the upright picture to its place in the film as it
         * was taken: 0 to 1 from the bottom left, as the chip counts.
         */
        private fun ofPixel(film: FilmReader): FloatArray {
            val (w, h) = 1.0 / film.size.width to 1.0 / film.size.height
            // The start, one pixel to the right, and one down.
            val places = when (film.turned) {
                90 -> doubleArrayOf(0.0, 0.0, 0.0, h, w, 0.0)
                180 -> doubleArrayOf(1.0, 0.0, -w, 0.0, 0.0, h)
                270 -> doubleArrayOf(1.0, 1.0, 0.0, -h, -w, 0.0)
                else -> doubleArrayOf(0.0, 1.0, w, 0.0, 0.0, -h)
            }
            val (startX, startY) = places[0].toFloat() to places[1].toFloat()
            return floatArrayOf(
                places[2].toFloat(), places[3].toFloat(), 0f, 0f,
                places[4].toFloat(), places[5].toFloat(), 0f, 0f,
                0f, 0f, 1f, 0f,
                startX, startY, 0f, 1f,
            )
        }
    }
}
