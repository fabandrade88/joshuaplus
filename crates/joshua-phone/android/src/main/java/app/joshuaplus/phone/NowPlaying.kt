package app.joshuaplus.phone

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import androidx.core.content.ContextCompat
import app.tauri.annotation.InvokeArg

/** Id of the only notification of the app. */
internal const val PLAYER_NOTIFICATION = 1
private const val CHANNEL = "player"

/** Covers are shown at most this large. */
private const val COVER_PIXELS = 512

@InvokeArg
internal class Song {
    var title = ""
    var artist: String? = null
    var cover: String? = null
    var durationSecs = 0.0
    var positionSecs = 0.0
    var playing = false
    var speed = 1f
}

/**
 * The song on the lock screen and in the quick settings, and the buttons
 * there, on headphones and in cars. Used on the main thread only.
 */
internal class NowPlaying(private val context: Context, private val events: Events) {
    private val notifications = context.getSystemService(NotificationManager::class.java)
    private val session = MediaSession(context, "Joshua+")
    private var cover: Pair<String, Bitmap?>? = null
    private var song: Song? = null

    /** Shown once the song has played: opening one is no reason to appear. */
    private var shown = false

    @Volatile
    var isPlaying = false
        private set

    var hasNext = false
        set(value) {
            field = value
            refresh()
        }

    fun start() {
        val name = context.getString(R.string.player_channel)
        val channel = NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_LOW)
        channel.setShowBadge(false)
        notifications.createNotificationChannel(channel)
        session.setSessionActivity(openApp())
        session.setCallback(object : MediaSession.Callback() {
            override fun onPlay() = events.play()

            override fun onPause() = events.pause()

            override fun onStop() = events.pause()

            override fun onSkipToNext() = events.next()

            override fun onSkipToPrevious() = events.previous()

            override fun onSeekTo(pos: Long) = events.seek(pos / 1000.0)
        })
        val filter = IntentFilter().apply { Button.entries.forEach { addAction(it.action) } }
        ContextCompat.registerReceiver(context, buttons, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
        // Whatever an app that was killed left behind.
        notifications.cancel(PLAYER_NOTIFICATION)
    }

    fun show(song: Song?) {
        this.song = song
        isPlaying = song?.playing ?: false
        if (song == null) return hide()
        if (cover?.first != song.cover) cover = song.cover?.let { it to picture(it) }
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, song.title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, song.artist)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, millis(song.durationSecs))
                .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover?.second)
                .build()
        )
        refresh()
    }

    /** The notification a playing app has to show, also while the song is about to change. */
    fun notification(): Notification {
        shown = true
        session.isActive = true
        val builder = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_player)
            .setContentTitle(song?.title ?: "Joshua+")
            .setContentText(song?.artist)
            .setLargeIcon(cover?.second)
            .setContentIntent(openApp())
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOngoing(isPlaying)
        val style = Notification.MediaStyle().setMediaSession(session.sessionToken)
        // Android 13 and later draw the buttons of the session instead.
        val offered = listOfNotNull(
            Button.PREVIOUS, if (isPlaying) Button.PAUSE else Button.PLAY, if (hasNext) Button.NEXT else null
        )
        offered.forEach { builder.addAction(it.action()) }
        style.setShowActionsInCompactView(*offered.indices.toList().toIntArray())
        return builder.setStyle(style).build()
    }

    /** Takes the song off the lock screen. */
    fun hide() {
        shown = false
        session.isActive = false
        notifications.cancel(PLAYER_NOTIFICATION)
    }

    private fun refresh() {
        val song = song ?: return
        var actions = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO
        if (hasNext) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
        val state = if (song.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(actions)
                .setState(state, millis(song.positionSecs), if (song.playing) song.speed else 0f)
                .build()
        )
        if (shown) notifications.notify(PLAYER_NOTIFICATION, notification())
    }

    private fun millis(seconds: Double) = (seconds * 1000).toLong()

    private fun picture(path: String): Bitmap? {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, size)
        var shrink = 1
        while (maxOf(size.outWidth, size.outHeight) / (shrink * 2) >= COVER_PIXELS) shrink *= 2
        return BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = shrink })
    }

    private fun openApp(): PendingIntent? {
        val open = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return null
        return PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE)
    }

    private enum class Button(val icon: Int, val label: Int) {
        PREVIOUS(R.drawable.ic_previous, R.string.previous_song),
        PLAY(R.drawable.ic_play, R.string.play),
        PAUSE(R.drawable.ic_pause, R.string.pause),
        NEXT(R.drawable.ic_next, R.string.next_song);

        val action = "app.joshuaplus.phone.$name"
    }

    private fun Button.action(): Notification.Action {
        val intent = Intent(action).setPackage(context.packageName)
        val pressed = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
        return Notification.Action.Builder(Icon.createWithResource(context, icon), context.getString(label), pressed)
            .build()
    }

    private val buttons = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                Button.PREVIOUS.action -> events.previous()
                Button.PLAY.action -> events.play()
                Button.PAUSE.action -> events.pause()
                Button.NEXT.action -> events.next()
            }
        }
    }
}
