package app.joshuaplus.phone

import android.annotation.SuppressLint
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager

/** A task that takes longer than this has got stuck, and the phone may sleep. */
private const val LONGEST_TASK_MS = 60_000L

/** Between two songs nothing plays for a moment. */
private const val LINGER_MS = 3_000L

/**
 * Tells Android that the app is at work, so that it goes on while nobody sees
 * it. What the work is, and when it is over, is decided by [Running].
 */
class PlayerService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Without the app there is nothing to go on with.
        Running.current?.started(this) ?: stopSelf()
        return START_NOT_STICKY
    }

    /** The user closed the app in the list of recent ones. */
    override fun onTaskRemoved(rootIntent: Intent?) {
        Running.current?.closed()
    }

    override fun onDestroy() {
        Running.current?.ended(this)
    }
}

/**
 * Keeps the app running in the background, but only while it plays, waits for
 * the end of a call that interrupted it, or finishes something short. Used on
 * the main thread only.
 */
internal class Running(private val context: Context, private val player: NowPlaying, private val events: Events) {
    private val main = Handler(Looper.getMainLooper())
    private val awake = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "joshua:playing")
        .apply { setReferenceCounted(false) }
    private val tasks = mutableSetOf<Int>()
    private var service: PlayerService? = null
    private val end = Runnable { if (!playing && tasks.isEmpty()) stop() }

    /** The sound output is open, or will open again after an interruption. */
    var playing = false
        set(value) {
            if (field == value) return
            field = value
            if (value) start()
            settle()
        }

    /**
     * The microphone is open: without saying so, a take would go silent as soon
     * as the phone is locked.
     */
    var recording = false
        set(value) {
            if (field == value) return
            field = value
            if (playing) start()
        }

    init {
        current = this
    }

    fun begin(task: Int) {
        tasks += task
        main.postDelayed({ end(task) }, LONGEST_TASK_MS)
        settle()
    }

    fun end(task: Int) {
        if (tasks.remove(task)) settle()
    }

    @SuppressLint("WakelockTimeout") // Nobody knows how long the music will play.
    private fun settle() {
        main.removeCallbacks(end)
        if (playing || tasks.isNotEmpty()) {
            if (playing) awake.acquire() else awake.acquire(LONGEST_TASK_MS)
        } else {
            if (awake.isHeld) awake.release()
            main.postDelayed(end, LINGER_MS)
        }
    }

    private fun start() {
        service?.let { return foreground(it) }
        try {
            context.startForegroundService(Intent(context, PlayerService::class.java))
        } catch (e: IllegalStateException) {
            // Android allows it only after the user did something.
            events.note("no service to play with: ${e.javaClass.simpleName}")
        }
    }

    fun started(service: PlayerService) {
        this.service = service
        // Always: Android counts an app that asked for it and does not do it
        // as broken.
        foreground(service)
        settle()
    }

    private fun foreground(service: PlayerService) {
        var work = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
        // Android 10 has no such type, and needs none.
        if (recording && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            work = work or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        }
        service.startForeground(PLAYER_NOTIFICATION, player.notification(), work)
    }

    /** The paused song stays on the lock screen. */
    private fun stop() {
        service?.stopForeground(Service.STOP_FOREGROUND_DETACH)
        service?.stopSelf()
        service = null
    }

    fun ended(service: PlayerService) {
        if (this.service === service) this.service = null
    }

    fun closed() {
        events.pause()
        stop()
        player.hide()
    }

    companion object {
        /** There is one app, and Android makes the service without asking it. */
        @SuppressLint("StaticFieldLeak") // It knows the app, which stays, and no screen.
        var current: Running? = null
            private set
    }
}
