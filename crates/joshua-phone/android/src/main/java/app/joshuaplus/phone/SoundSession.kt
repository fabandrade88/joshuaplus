package app.joshuaplus.phone

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.audiofx.AcousticEchoCanceler
import android.media.audiofx.AutomaticGainControl
import android.media.audiofx.NoiseSuppressor
import android.os.Handler
import android.os.HandlerThread
import androidx.core.content.ContextCompat

/** Time a song has to go on after an interruption. */
private const val START_WITHIN_MS = 5_000L

/**
 * How the app's sound lives with the rest of the phone: calls, headphones and
 * other apps that play. Everything runs on one thread of its own ([run]).
 */
internal class SoundSession(
    private val context: Context,
    private val events: Events,
    private val isPlaying: () -> Boolean,
    /** Playing, or about to go on after an interruption. */
    private val atWork: (Boolean) -> Unit,
) {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val queue = Handler(HandlerThread("joshua-sound").apply { start() }.looper)
    private val inputs = Inputs(context, audio)
    private var outputOpen = false

    /** The microphone is open, or about to be. */
    private var recording = false

    /** What is recorded from. */
    private var input: AudioDeviceInfo? = null

    /** What Android does to the open input was written into the log. */
    private var examined = false

    /** What the app asked Android for. */
    private var focus: AudioFocusRequest? = null

    /** Android gave it, and no call has taken it away for a while. */
    private var focused = false

    /** A call or the assistant stopped a song that was playing. */
    private var interrupted = false

    fun run(work: () -> Unit) {
        queue.post(work)
    }

    fun start() = inputs.watch(queue, events::inputsChanged)

    fun setOutput(open: Boolean) {
        if (open) {
            takeFocus()
            // A song that starts now is not waiting any more.
            interrupted = false
        }
        if (open != outputOpen) {
            if (open) registerUnplugged() else context.unregisterReceiver(unplugged)
        }
        outputOpen = open
        settle()
    }

    private fun settle() {
        val working = outputOpen || interrupted
        if (!working && !recording) dropFocus()
        atWork(working)
    }

    // ── Other apps ──────────────────────────────────────────────────────────

    /** The first sound stops the music of another app; opening Joshua+ does not. */
    private fun takeFocus() {
        if (focused) return
        val music = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
        // While somebody records, not even a message may sound.
        val gain = if (recording) AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE else AudioManager.AUDIOFOCUS_GAIN
        val request = AudioFocusRequest.Builder(gain)
            .setAudioAttributes(music)
            .setOnAudioFocusChangeListener(::focusChanged, queue)
            .build()
        if (audio.requestAudioFocus(request) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            throw PhoneError("io", "another app does not let go of the sound")
        }
        focus = request
        focused = true
    }

    private fun dropFocus() {
        focus?.let(audio::abandonAudioFocusRequest)
        focus = null
        focused = false
    }

    private fun focusChanged(change: Int) {
        when (change) {
            AudioManager.AUDIOFOCUS_GAIN -> {
                focused = true
                if (interrupted) resume()
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                focused = false
                interrupted = interrupted || isPlaying()
                events.pause()
            }
            AudioManager.AUDIOFOCUS_LOSS -> {
                interrupted = false
                dropFocus()
                events.pause()
            }
            // Something short, such as a message: Android itself turns the
            // music down meanwhile.
            else -> return
        }
        settle()
    }

    private fun resume() {
        if (!isPlaying()) events.play()
        // If it does not start by then, it does not want to.
        queue.postDelayed({
            interrupted = false
            settle()
        }, START_WITHIN_MS)
    }

    // ── Recording ───────────────────────────────────────────────────────────

    /**
     * Chooses what is recorded from, before Rust opens it. There is nothing to
     * change in Android's own sound, as there is on an iPhone.
     */
    fun setRecording(on: Boolean, chosen: String?): Map<String, Any?> {
        if (on != recording) dropFocus() // to ask for it in the other way
        recording = on
        interrupted = false // a take that a call ended does not go on
        examined = false
        input = if (on) inputs.pick(chosen) else null
        input?.let { events.note("recording from ${it.productName} [${it.type}], id ${it.id}") }
        if (on) takeFocus()
        settle()
        return emptyMap()
    }

    fun inputs(): List<Map<String, Any>> = inputs.connected().map {
        mapOf(
            "id" to inputs.idOf(it),
            "name" to inputs.nameOf(it),
            "active" to (it.id == input?.id),
            "device" to "aaudio:${it.id}", // what cpal calls it
        )
    }

    /**
     * How long the devices themselves take. Android's times of each block of
     * sound are those of the moment it is heard or was recorded, so nothing is
     * left to add.
     */
    fun delay(): Map<String, Any> {
        examine()
        val output = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).joinToString { "${it.productName} [${it.type}]" }
        return mapOf(
            "input" to 0, "output" to 0, "block" to 0, "wired" to false,
            "from" to input?.productName?.toString().orEmpty(), "to" to output,
        )
    }

    /**
     * A take is saved as it arrived. Android does not touch the sound of the
     * source that is used (6, voice recognition) by default, but a phone can
     * have an opinion of its own: whatever it added is switched off.
     */
    private fun examine() {
        if (examined) return
        for (taken in audio.activeRecordingConfigurations) {
            examined = true
            val effects = taken.effects.map { it.name }
            events.note("source ${taken.clientAudioSource}, ${taken.format.sampleRate} Hz, effects $effects")
            val session = taken.clientAudioSessionId
            val processors = listOf(
                AutomaticGainControl.isAvailable() to AutomaticGainControl::create,
                NoiseSuppressor.isAvailable() to NoiseSuppressor::create,
                AcousticEchoCanceler.isAvailable() to AcousticEchoCanceler::create,
            )
            if (effects.isEmpty()) continue
            for ((available, create) in processors) {
                val effect = if (available) create(session) else null
                if (effect?.enabled == true) effect.enabled = false
            }
        }
    }

    // ── Headphones ──────────────────────────────────────────────────────────

    /** Unplugged headphones must not play to the whole room. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = events.pause()
    }

    private fun registerUnplugged() {
        val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        ContextCompat.registerReceiver(context, unplugged, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
    }
}
