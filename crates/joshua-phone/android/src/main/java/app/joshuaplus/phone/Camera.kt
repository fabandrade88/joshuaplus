// The phone's camera: its picture lies behind the interface, which leaves room
// for it, and is filmed while a take is recorded. The camera never touches the
// sound; the recorder has it, from whatever input the user chose.
package app.joshuaplus.phone

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.graphics.Color
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.MediaCodec
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Range
import android.util.Size
import android.view.OrientationEventListener
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import java.io.File
import java.util.concurrent.Executor

private val FULL_HD = Size(1920, 1080)

/** 30 pictures a second, also when it is dark: a musician moves. */
private val STEADY = Range(30, 30)
private const val OPENS_WITHIN_MS = 8_000L

internal class Camera(private val activity: Activity, private val events: Events) {
    private val manager = activity.getSystemService(CameraManager::class.java)
    private val main = Handler(Looper.getMainLooper())

    /** Everything about the camera and the film happens here. */
    private val queue = Handler(HandlerThread("joshua-camera").apply { start() }.looper)
    private val executor = Executor(queue::post)

    /** The camera the user wants to see. */
    private var lens: Lens? = null

    /** Where the picture is shown. The system takes it away with the app's screen. */
    private var screen: Surface? = null
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null

    /** Ready to film, or filming. */
    private var film: Film? = null
    private var filming = false
    private var opened: ((PhoneError?) -> Unit)? = null

    /** Main thread only. */
    private var preview: Preview? = null
    private val held = HeldPhone(activity)

    // ── Opening and closing ─────────────────────────────────────────────────

    /** Shows a camera behind [webView], or changes to the other one. */
    fun open(front: Boolean, webView: WebView, answer: (Result<Map<String, Boolean>>) -> Unit) {
        queue.post {
            shut()
            val lenses = manager.cameraIdList.mapNotNull { Lens.of(manager, it) }
            val wanted = lenses.find { it.front == front } ?: lenses.firstOrNull()
                ?: return@post answer(Result.failure(PhoneError("no_camera", "no camera on this device")))
            lens = wanted
            val view = mapOf("front" to wanted.front, "canFlip" to lenses.any { it.front != wanted.front })
            opened = { problem -> answer(if (problem == null) Result.success(view) else Result.failure(problem)) }
            queue.postDelayed({ if (lens === wanted) failed("the camera does not open") }, OPENS_WITHIN_MS)
            main.post { show(wanted, webView) }
        }
    }

    private fun show(lens: Lens, webView: WebView) {
        held.enable()
        val shown = preview ?: Preview(activity) { surface -> queue.post { screenChanged(surface) } }.also {
            // The page is transparent where the picture is to be seen.
            webView.setBackgroundColor(Color.TRANSPARENT)
            (webView.parent as ViewGroup).addView(it, 0)
            preview = it
        }
        shown.show(lens)
    }

    fun close(done: () -> Unit) {
        main.post {
            held.disable()
            preview?.let { (it.parent as ViewGroup).removeView(it) }
            preview = null
        }
        queue.post {
            lens = null
            opened = null
            shut()
            done()
        }
    }

    /** Without a screen the camera is off, and it comes back with it. */
    private fun screenChanged(surface: Surface?) {
        screen = surface
        if (surface == null) stopped() else start()
    }

    @SuppressLint("MissingPermission") // The plugin asked for it.
    private fun start() {
        val wanted = lens
        if (wanted == null || screen == null || device != null) return
        try {
            manager.openCamera(wanted.id, executor, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    if (lens !== wanted || screen == null || device != null) return camera.close()
                    device = camera
                    prepare()
                }

                // A call, or another app with more right to it.
                override fun onDisconnected(camera: CameraDevice) = gone(camera, "the camera was taken away")

                override fun onError(camera: CameraDevice, error: Int) = gone(camera, "camera error $error")
            })
        } catch (e: CameraAccessException) {
            failed("camera problem ${e.reason}")
        }
    }

    /** Shows the picture, with an encoder at hand that can begin at once. */
    private fun prepare() {
        val (camera, wanted, target) = Triple(device ?: return, lens ?: return, screen ?: return)
        val next = Film(wanted.size, queue, ::stopped)
        val outputs = listOf(OutputConfiguration(target), OutputConfiguration(next.surface))
        val state = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(ready: CameraCaptureSession) {
                if (device !== camera) return
                session = ready
                look(target)
                answerOpen(null)
            }

            override fun onConfigureFailed(refused: CameraCaptureSession) = failed("the camera refuses this picture")
        }
        film = next
        camera.createCaptureSession(SessionConfiguration(SessionConfiguration.SESSION_REGULAR, outputs, executor, state))
    }

    /** From now on, every picture goes to these [targets]. */
    private fun look(vararg targets: Surface) {
        val (ready, wanted) = Pair(session ?: return, lens ?: return)
        runCatching {
            val request = ready.device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
            targets.forEach(request::addTarget)
            if (wanted.steady) request.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, STEADY)
            // The phone stands still, and the film shows what the screen shows.
            request.set(CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE, CameraMetadata.CONTROL_VIDEO_STABILIZATION_MODE_OFF)
            ready.setSingleRepeatingRequest(request.build(), executor, object : CameraCaptureSession.CaptureCallback() {})
        }.onFailure { stopped() }
    }

    private fun gone(camera: CameraDevice, why: String) {
        if (device === camera) stopped() else camera.close()
        failed(why)
    }

    private fun failed(why: String) = answerOpen(PhoneError("unavailable", why))

    private fun answerOpen(problem: PhoneError?) {
        opened?.invoke(problem)
        opened = null
    }

    /** The camera is gone, and nobody asked for it. What was filmed stays. */
    private fun stopped() {
        if (filming) {
            closeDevice()
            film?.finish { }
            events.cameraStopped()
        } else shut()
    }

    private fun shut() {
        closeDevice()
        film?.release()
        film = null
        filming = false
    }

    private fun closeDevice() {
        session = null
        device?.close()
        device = null
    }

    // ── Filming ─────────────────────────────────────────────────────────────

    /**
     * Films into a new file, and answers with the time of the first picture on
     * the clock that `hostTime` reads. A film that has begun keeps its shape.
     */
    fun film(to: File, answer: (Result<Double>) -> Unit) {
        queue.post {
            val (next, wanted, target) = Triple(film, lens, screen)
            if (next == null || wanted == null || target == null || session == null || filming) {
                return@post answer(Result.failure(PhoneError("unavailable", "the camera is not ready")))
            }
            filming = true
            val turned = wanted.turnedFor(held.degrees)
            val begun = { first: Result<Double> ->
                first.onSuccess { events.note("filming ${wanted.size}, turned by $turned, first picture ${ageMs(it)} ms ago") }
                answer(first)
            }
            runCatching { next.begin(to, turned, begun) }.onFailure { answer(Result.failure(it)) }
            look(target, next.surface)
        }
    }

    private fun ageMs(takenAt: Double) = Math.round(System.nanoTime() / 1e6 - takenAt * 1e3)

    fun stopFilm(answer: (Result<Map<String, Int>>) -> Unit) {
        queue.post {
            val done = film
            if (done == null || !filming) {
                return@post answer(Result.failure(PhoneError("unavailable", "nothing is filmed")))
            }
            screen?.let { look(it) }
            done.finish { count ->
                film = null
                filming = false
                answer(count)
                // The next film needs a new encoder. If the camera was gone,
                // this opens it again.
                if (device != null) prepare() else start()
            }
        }
    }
}

/** One of the phone's cameras. */
private class Lens(val id: String, val front: Boolean, val size: Size, val steady: Boolean, val turned: Int) {
    /** How far the film has to be turned to be upright, with the phone held like this. */
    fun turnedFor(held: Int) = Math.floorMod(if (front) turned - held else turned + held, 360)

    companion object {
        fun of(manager: CameraManager, id: String): Lens? {
            val about = manager.getCameraCharacteristics(id)
            val facing = about[CameraCharacteristics.LENS_FACING]
            val sizes = about[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]
            if (sizes == null || facing == null || facing == CameraMetadata.LENS_FACING_EXTERNAL) return null
            val size = best(sizes.getOutputSizes(MediaCodec::class.java), sizes.getOutputSizes(SurfaceHolder::class.java))
            val steady = about[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES].orEmpty().contains(STEADY)
            val turned = about[CameraCharacteristics.SENSOR_ORIENTATION] ?: 0
            return size?.let { Lens(id, facing == CameraMetadata.LENS_FACING_FRONT, it, steady, turned) }
        }

        /** Full HD, or the largest below it; wide rather than tall. */
        private fun best(film: Array<Size>?, screen: Array<Size>?): Size? {
            val both = film.orEmpty().toSet().intersect(screen.orEmpty().toSet())
            return both.filter { it.width <= FULL_HD.width && it.height <= FULL_HD.height }
                .maxWithOrNull(compareBy({ it.width * 9 == it.height * 16 }, { it.width * it.height }))
        }
    }
}

/**
 * Which way up the phone is held, in quarter turns clockwise, so that a film
 * is upright with the rotation of the screen locked too. Lying on a table
 * changes nothing.
 */
private class HeldPhone(context: Context) : OrientationEventListener(context) {
    @Volatile
    var degrees = 0
        private set

    override fun onOrientationChanged(orientation: Int) {
        if (orientation != ORIENTATION_UNKNOWN) degrees = (orientation + 45) / 90 * 90 % 360
    }
}

/**
 * What the camera sees, as large as it fits. The system turns the picture with
 * the screen, and mirrors the one of the front camera.
 */
@SuppressLint("ViewConstructor") // Never made from a layout file.
private class Preview(context: Context, private val changed: (Surface?) -> Unit) : FrameLayout(context), SurfaceHolder.Callback {
    private val picture = SurfaceView(context)
    private var lens: Lens? = null

    init {
        setBackgroundColor(Color.BLACK)
        picture.holder.addCallback(this)
        addView(picture)
    }

    fun show(lens: Lens) {
        this.lens = lens
        val holder = picture.holder
        val ready = holder.surface.isValid && holder.surfaceFrame.run { width() == lens.size.width && height() == lens.size.height }
        holder.setFixedSize(lens.size.width, lens.size.height)
        requestLayout()
        if (ready) changed(holder.surface)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val shown = lens ?: return
        val screen = display?.rotation ?: Surface.ROTATION_0
        val upright = (shown.turned + screen * 90) % 180 != 0
        val (long, short) = Pair(shown.size.width, shown.size.height)
        val (wide, tall) = if (upright) Pair(short, long) else Pair(long, short)
        val scale = minOf((right - left) / wide.toFloat(), (bottom - top) / tall.toFloat())
        val (width, height) = Pair((wide * scale).toInt(), (tall * scale).toInt())
        val (x, y) = Pair((right - left - width) / 2, (bottom - top - height) / 2)
        picture.layout(x, y, x + width, y + height)
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (Size(width, height) == lens?.size) changed(holder.surface)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) = changed(null)
}
