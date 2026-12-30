package app.joshuaplus.mobile

import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import androidx.activity.SystemBarStyle
import androidx.activity.addCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        // Light signs on the dark app, whatever the phone is set to.
        val bars = SystemBarStyle.dark(Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        // Before Android 12, "back" on the first screen would end the app.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) onBackPressedDispatcher.addCallback { moveTaskToBack(true) }
        super.onCreate(savedInstanceState)
        keepClearOfTheSystem(findViewById(android.R.id.content))
    }

    /**
     * Keeps the interface out from under the status bar, the gesture bar, the
     * camera hole and the keyboard. Android's web view tells a page about them
     * only from version 144 on, so the room is made here, and the page is told
     * that nothing is in its way.
     */
    private fun keepClearOfTheSystem(content: View) {
        val taken = WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime()
        ViewCompat.setOnApplyWindowInsetsListener(content) { view, all ->
            val room = all.getInsets(taken)
            view.setPadding(room.left, room.top, room.right, room.bottom)
            WindowInsetsCompat.Builder(all).setInsets(taken, Insets.NONE).build()
        }
    }
}
