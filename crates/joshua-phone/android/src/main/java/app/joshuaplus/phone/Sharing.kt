package app.joshuaplus.phone

import android.app.Activity
import android.content.ClipData
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.FileProvider
import java.io.File
import kotlin.concurrent.thread

/** Hands files of the library to the app the user picks, and to no other. */
class SharedFiles : FileProvider()

/** Android's sheet to send a file to another app or a person. */
internal object ShareSheet {
    fun intent(context: Context, file: File): Intent {
        val address = addressOf(context, file)
        val type = typeOf(file)
        val send = Intent(Intent.ACTION_SEND)
            .setType(type)
            .putExtra(Intent.EXTRA_STREAM, address)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // The sheet shows the name, and a picture of a video, from this.
        send.clipData = ClipData.newRawUri(file.name, address)
        // Android's sheet has no way to keep the file on the phone.
        val save = Intent(context, SaveActivity::class.java).setDataAndType(address, type)
            .putExtra(Intent.EXTRA_TITLE, file.name)
        return Intent.createChooser(send, null).putExtra(Intent.EXTRA_INITIAL_INTENTS, arrayOf(save))
    }

    /** Opens a file in the app that the phone has for it. */
    fun show(context: Context, file: File): Intent = Intent(Intent.ACTION_VIEW)
        .setDataAndType(addressOf(context, file), typeOf(file))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)

    private fun addressOf(context: Context, file: File): Uri =
        FileProvider.getUriForFile(context, "${context.packageName}.shared", file)

    private fun typeOf(file: File): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
}

/** Asks where to save a shared file, and saves it there. */
class SaveActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val type = intent.type ?: return finish()
        val place = registerForActivityResult(ActivityResultContracts.CreateDocument(type)) { save(it) }
        if (savedInstanceState == null) place.launch(intent.getStringExtra(Intent.EXTRA_TITLE).orEmpty())
    }

    private fun save(to: Uri?) {
        val from = intent.data
        if (to == null || from == null) return finish()
        thread(name = "joshua-save") {
            val saved = runCatching {
                contentResolver.openInputStream(from)!!.use { source ->
                    contentResolver.openOutputStream(to, "wt")!!.use { source.copyTo(it) }
                }
            }.isSuccess
            runOnUiThread {
                if (!saved) Toast.makeText(this, R.string.save_failed, Toast.LENGTH_LONG).show()
                finish()
            }
        }
    }
}

/** Songs that another app hands over with "Open with" or "Share". */
internal object IncomingSongs {
    /** The addresses in an intent, once. */
    fun take(activity: Activity, intent: Intent): List<String> {
        // Opening the app from the list of recent ones repeats its last intent.
        val again = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        val songs = when {
            again -> emptyList()
            intent.action == Intent.ACTION_VIEW -> listOfNotNull(intent.data)
            intent.action == Intent.ACTION_SEND || intent.action == Intent.ACTION_SEND_MULTIPLE -> attached(intent)
            else -> emptyList()
        }
        activity.intent = Intent(Intent.ACTION_MAIN)
        // A plain path would be one of the app's own files, or one it cannot read.
        return songs.filter { it.scheme == ContentResolver.SCHEME_CONTENT }.map(Uri::toString)
    }

    /** Android copies what is shared into the clip data, with the permission to read it. */
    private fun attached(intent: Intent): List<Uri> {
        val clip = intent.clipData ?: return emptyList()
        return (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
    }
}
