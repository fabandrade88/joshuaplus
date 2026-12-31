// What Rust can ask of an Android phone. Each method answers one command of
// `app/src-tauri/src/native.rs`; the work is in the other files.
//
// Tauri calls them on the main thread, one after the other, so nothing here
// may wait: slow work moves to another thread and answers from there.
package app.joshuaplus.phone

import android.Manifest
import android.app.Activity
import android.app.ActivityManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.core.net.toUri
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.Executors

@InvokeArg
internal class ListenArgs {
    lateinit var events: Channel
}

@InvokeArg
internal class NowPlayingArgs {
    var song: Song? = null
}

@InvokeArg
internal class SwitchArgs {
    var on = false
}

@InvokeArg
internal class TaskArgs {
    var id = 0
}

@InvokeArg
internal class PathArgs {
    var path = ""
}

@InvokeArg
internal class AddressArgs : Limits() {
    var address = ""
    var to = ""
}

@InvokeArg
internal class RecordingArgs {
    var on = false
    var input: String? = null
}

@InvokeArg
internal class CameraArgs {
    var front = false
}

@InvokeArg
internal class FilmArgs {
    var film = ""
    var at = 0.0
    var copied = false
    var look: Look? = null
    var side = 0
}

@InvokeArg
internal class VideoArgs {
    lateinit var parts: Parts
    lateinit var progress: Channel
    var to = ""
}

@InvokeArg
internal class SoundArgs {
    var sound = ""
    var to = ""
    lateinit var progress: Channel
}

@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = "microphone"),
        Permission(strings = [Manifest.permission.CAMERA], alias = "camera"),
    ]
)
class PhonePlugin(private val activity: Activity) : Plugin(activity) {
    private val app = activity.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val files = Executors.newCachedThreadPool()
    private val events = Events()
    private val player = NowPlaying(app, events)
    private val running = Running(app, player, events)
    private val sound = SoundSession(app, events, { player.isPlaying }) { atWork ->
        main.post { running.playing = atWork }
    }
    private val camera = Camera(activity, events)
    private val documents = Documents(app)
    private val folders = Folders(app, documents)

    private lateinit var page: WebView

    override fun load(webView: WebView) {
        // The volume buttons turn the music, also while it is paused.
        activity.volumeControlStream = AudioManager.STREAM_MUSIC
        page = webView
    }

    // ── Events ──────────────────────────────────────────────────────────────

    /**
     * The first call: gets everything ready, and from now on sends what happens
     * outside the app to Rust (see `Event`).
     */
    @Command
    fun listen(invoke: Invoke) {
        events.channel = invoke.parseArgs(ListenArgs::class.java).events
        player.start()
        sound.start()
        invoke.resolve()
        open(activity.intent)
    }

    override fun onStop(activity: AppCompatActivity) = events.visible(false)

    override fun onResume(activity: AppCompatActivity) = events.visible(true)

    override fun onNewIntent(intent: Intent) = open(intent)

    private fun open(intent: Intent) {
        val songs = IncomingSongs.take(activity, intent)
        if (songs.isNotEmpty()) events.opened(songs)
    }

    // ── Playing ─────────────────────────────────────────────────────────────

    @Command
    fun setNowPlaying(invoke: Invoke) {
        player.show(invoke.parseArgs(NowPlayingArgs::class.java).song)
        invoke.resolve()
    }

    /** Whether the "next" button has somewhere to go. */
    @Command
    fun setHasNext(invoke: Invoke) {
        player.hasNext = invoke.parseArgs(SwitchArgs::class.java).on
        invoke.resolve()
    }

    /** The sound output opens or has closed. */
    @Command
    fun setOutput(invoke: Invoke) {
        val on = invoke.parseArgs(SwitchArgs::class.java).on
        sound.run { invoke.finish { sound.setOutput(on) } }
    }

    /**
     * Asks for time to finish something short, such as opening the next song
     * while the phone is locked.
     */
    @Command
    fun beginTask(invoke: Invoke) {
        running.begin(invoke.parseArgs(TaskArgs::class.java).id)
        invoke.resolve()
    }

    @Command
    fun endTask(invoke: Invoke) {
        running.end(invoke.parseArgs(TaskArgs::class.java).id)
        invoke.resolve()
    }

    /**
     * What the app may take before the system closes it. Android sets no limit
     * for native memory: half of what the phone has is safe with others open.
     */
    @Command
    fun freeMemory(invoke: Invoke) {
        val memory = ActivityManager.MemoryInfo()
        activity.getSystemService(ActivityManager::class.java).getMemoryInfo(memory)
        invoke.finish { value(memory.totalMem / 2) }
    }

    // ── Recording ───────────────────────────────────────────────────────────

    /** Asks the user the first time; afterwards the system remembers. */
    @Command
    fun requestMicrophone(invoke: Invoke) {
        if (getPermissionState("microphone") == PermissionState.GRANTED) return microphoneAnswered(invoke)
        requestPermissionForAlias("microphone", invoke, "microphoneAnswered")
    }

    @PermissionCallback
    fun microphoneAnswered(invoke: Invoke) =
        invoke.finish { value(getPermissionState("microphone") == PermissionState.GRANTED) }

    @Command
    fun setRecordingSession(invoke: Invoke) {
        val args = invoke.parseArgs(RecordingArgs::class.java)
        sound.run {
            invoke.finish { sound.setRecording(args.on, args.input) }
            main.post { running.recording = args.on }
        }
    }

    @Command
    fun audioInputs(invoke: Invoke) = sound.run { invoke.finish(sound::inputs) }

    /** How long the sound devices take: recordings are lined up with it. */
    @Command
    fun soundDelay(invoke: Invoke) = sound.run { invoke.finish(sound::delay) }

    /** The clock of the pictures and of AAudio, in seconds. */
    @Command
    fun hostTime(invoke: Invoke) = invoke.finish { value(System.nanoTime() / 1e9) }

    // ── Filming ─────────────────────────────────────────────────────────────

    /** Shows a camera behind the interface. Asks the user the first time. */
    @Command
    fun openCamera(invoke: Invoke) {
        if (getPermissionState("camera") == PermissionState.GRANTED) return cameraAnswered(invoke)
        requestPermissionForAlias("camera", invoke, "cameraAnswered")
    }

    @PermissionCallback
    fun cameraAnswered(invoke: Invoke) {
        if (getPermissionState("camera") != PermissionState.GRANTED) {
            return invoke.reject("the camera is not allowed", "camera_denied")
        }
        camera.open(invoke.parseArgs(CameraArgs::class.java).front, page) { invoke.finish(it::getOrThrow) }
    }

    @Command
    fun closeCamera(invoke: Invoke) = camera.close(invoke::resolve)

    @Command
    fun startFilming(invoke: Invoke) {
        val to = File(invoke.parseArgs(PathArgs::class.java).path)
        camera.film(to) { first -> invoke.finish { value(first.getOrThrow()) } }
    }

    @Command
    fun stopFilming(invoke: Invoke) = camera.stopFilm { invoke.finish(it::getOrThrow) }

    // ── Videos to share ─────────────────────────────────────────────────────

    /** Ends the video that is being made. */
    @Volatile
    private var making = Stop()

    @Command
    fun filmShape(invoke: Invoke) {
        val args = invoke.parseArgs(FilmArgs::class.java)
        invoke.finishOn(files) { Video.shape(File(args.film)) }
    }

    @Command
    fun filmRange(invoke: Invoke) {
        val args = invoke.parseArgs(FilmArgs::class.java)
        invoke.finishOn(files) { Video.range(File(args.film), args.at, args.copied) }
    }

    @Command
    fun filmStill(invoke: Invoke) {
        val args = invoke.parseArgs(FilmArgs::class.java)
        invoke.finishOn(files) {
            value(Base64.encodeToString(Video.still(File(args.film), args.at, args.look, args.side), Base64.NO_WRAP))
        }
    }

    @Command
    fun makeVideo(invoke: Invoke) {
        val args = invoke.parseArgs(VideoArgs::class.java)
        val stop = Stop().also { making = it }
        invoke.finishOn(files) { Video.make(args.parts, File(args.to), stop, telling(args.progress)) }
    }

    @Command
    fun encodeSound(invoke: Invoke) {
        val args = invoke.parseArgs(SoundArgs::class.java)
        invoke.finishOn(files) { SoundFile.encode(File(args.sound), File(args.to), telling(args.progress)) }
    }

    /** Tells Rust how far something is, at most a hundred times. */
    private fun telling(progress: Channel): (Double) -> Unit {
        var told = 0.0
        return { done ->
            if (done >= told + 0.01) {
                told = done
                progress.sendObject(value(done))
            }
        }
    }

    @Command
    fun cancelVideo(invoke: Invoke) {
        making.now()
        invoke.resolve()
    }

    /** In the phone's own player. */
    @Command
    fun playVideo(invoke: Invoke) {
        val file = File(invoke.parseArgs(PathArgs::class.java).path)
        invoke.finish {
            try {
                activity.startActivity(ShareSheet.show(activity, file))
            } catch (_: ActivityNotFoundException) {
                throw PhoneError("unavailable", "no app plays videos")
            }
        }
    }

    // ── Files ───────────────────────────────────────────────────────────────

    @Command
    fun shareFile(invoke: Invoke) {
        val file = File(invoke.parseArgs(PathArgs::class.java).path)
        startActivityForResult(invoke, ShareSheet.intent(activity, file), "shared")
    }

    /** Whatever the user did with the sheet, it is closed. */
    @ActivityCallback
    fun shared(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult) = invoke.resolve()

    /** The name of a file that was picked, or that another app handed over. */
    @Command
    fun fileName(invoke: Invoke) {
        val address = invoke.parseArgs(AddressArgs::class.java).address.toUri()
        invoke.finishOn(files) { value(documents.nameOf(address)) }
    }

    @Command
    fun copyFile(invoke: Invoke) {
        val args = invoke.parseArgs(AddressArgs::class.java)
        files.execute { documents.copy(args.address.toUri(), File(args.to), args) { invoke.finish(it::getOrThrow) } }
    }

    @Command
    fun pickFolder(invoke: Invoke) = startActivityForResult(invoke, folders.pick(), "folderPicked")

    @ActivityCallback
    fun folderPicked(invoke: Invoke, result: ActivityResult) {
        val folder = result.data?.data?.takeIf { result.resultCode == Activity.RESULT_OK }
        if (folder == null) invoke.resolve() else invoke.finishOn(files) { folders.remember(folder) }
    }

    @Command
    fun renewFolder(invoke: Invoke) {
        val args = invoke.parseArgs(FolderArgs::class.java)
        invoke.finishOn(files) { folders.check(args) }
    }

    @Command
    fun listFolder(invoke: Invoke) {
        val args = invoke.parseArgs(ListArgs::class.java)
        files.execute { folders.list(args) { invoke.finish(it::getOrThrow) } }
    }

    @Command
    fun copyFromFolder(invoke: Invoke) {
        val args = invoke.parseArgs(CopyArgs::class.java)
        files.execute { folders.copy(args) { invoke.finish(it::getOrThrow) } }
    }
}
