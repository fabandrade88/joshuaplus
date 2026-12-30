package app.joshuaplus.phone

import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper

/**
 * How long to wait for another app that hands over files. There is no limit to
 * how long a big file may take, but when nothing has moved for a while the
 * answer is `folder_offline`, and it is given even if the other app never comes
 * back. Whoever ends it first, the work or the clock, answers; the other is
 * ignored.
 */
internal class Patience(private var limitSecs: Int, private val gaveUp: () -> Unit) {
    /** Tells the other app that nobody waits any more. */
    val signal = CancellationSignal()
    private val clock = Handler(Looper.getMainLooper())
    private var quietSecs = 0
    private var ended = false

    // Counts seconds the app was running for: a phone that slept is not a slow
    // provider.
    private val everySecond = object : Runnable {
        override fun run() {
            if (isTooLong()) {
                end(gaveUp)
                signal.cancel()
            } else {
                clock.postDelayed(this, 1_000)
            }
        }
    }

    init {
        clock.postDelayed(everySecond, 1_000)
    }

    @Synchronized
    private fun isTooLong(): Boolean = ++quietSecs > limitSecs

    /**
     * Something arrived. An app that sends once is expected to go on, so from
     * then on [limitSecs] can be shorter.
     */
    @Synchronized
    fun moved(limitSecs: Int = this.limitSecs) {
        quietSecs = 0
        this.limitSecs = limitSecs
    }

    /** Runs [work] unless it is over, and nothing can end it meanwhile. */
    @Synchronized
    fun <T> ifWaiting(work: () -> T): T {
        if (ended) throw folderOffline()
        return work()
    }

    /** Calls [answer] if nobody has answered before, and says whether it did. */
    fun end(answer: () -> Unit): Boolean {
        val first = synchronized(this) { !ended.also { ended = true } }
        if (first) {
            clock.removeCallbacks(everySecond)
            answer()
        }
        return first
    }
}

internal fun folderOffline() = PhoneError("folder_offline", "the app with the files did not answer")
