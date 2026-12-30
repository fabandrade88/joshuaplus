package app.joshuaplus.phone

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.os.OperationCanceledException
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import app.tauri.annotation.InvokeArg
import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream

private const val BLOCK_BYTES = 1 shl 20

@InvokeArg
internal open class Limits {
    /** Largest file that is taken. */
    var maxBytes = 0L

    /** Give up when nothing has moved for so long. */
    var quietSecs = 0

    /** The same while nothing has arrived yet. */
    var silentSecs = 0
}

/** One file of another app, chosen by the user, at a `content://` address. */
internal class Documents(private val context: Context) {
    private val files: ContentResolver get() = context.contentResolver

    /** Its name, with the extension of its type if it has none. */
    fun nameOf(address: Uri): String {
        checkForeign(address)
        val name = files.query(address, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: "song"
        if (File(name).extension.isNotEmpty()) return name
        val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(files.getType(address))
        return if (extension == null) name else "$name.$extension"
    }

    /**
     * Copies it to [to], which must not exist yet and does not exist after an
     * error. Waits for it as long as something arrives, if it is only in the
     * cloud. [done] is called once.
     */
    fun copy(address: Uri, to: File, limits: Limits, done: (Result<Unit>) -> Unit) {
        val patience = Patience(limits.silentSecs) { done(Result.failure(folderOffline())) }
        val result = runCatching {
            checkForeign(address)
            val opened = files.openAssetFileDescriptor(address, "r", patience.signal)
                ?: throw FileNotFoundException()
            opened.use { source -> source.createInputStream().use { write(it, to, limits, patience) } }
        }.recoverCatching { throw meaning(it) }
        // After giving up, nobody waits for the file any more either.
        if (!patience.end { done(result) }) to.delete()
    }

    private fun write(source: InputStream, to: File, limits: Limits, patience: Patience) {
        patience.ifWaiting { if (!to.createNewFile()) throw IOException("the file exists") }
        try {
            FileOutputStream(to).use { copy ->
                val block = ByteArray(BLOCK_BYTES)
                var left = limits.maxBytes
                while (true) {
                    val length = source.read(block)
                    if (length < 0) break
                    left -= length
                    if (left < 0) throw PhoneError("too_large", "larger than the app accepts")
                    patience.ifWaiting { copy.write(block, 0, length) }
                    patience.moved(limits.quietSecs)
                }
            }
        } catch (e: Exception) {
            to.delete() // half a song is of no use
            throw e
        }
    }

    /**
     * Another app must not talk this one into reading its own files, which are
     * within its reach but not within the reach of who sent the address.
     */
    private fun checkForeign(address: Uri) {
        val own = context.packageManager.getPackageInfo(
            context.packageName, android.content.pm.PackageManager.GET_PROVIDERS
        ).providers.orEmpty().flatMap { it.authority.orEmpty().split(';') }
        // `user@authority` means the same provider for another user.
        val authority = address.authority?.substringAfterLast('@')
        if (address.scheme != ContentResolver.SCHEME_CONTENT || authority == null || authority in own) {
            throw PhoneError("not_a_regular_file", "not a file of another app")
        }
    }

    companion object {
        /** What a failed read means to the user. */
        fun meaning(error: Throwable): Throwable = when (error) {
            is FileNotFoundException -> PhoneError("file_gone", "the file is no longer there")
            is SecurityException -> PhoneError("folder_denied", "the file may not be read")
            is OperationCanceledException -> folderOffline()
            else -> error
        }
    }
}
