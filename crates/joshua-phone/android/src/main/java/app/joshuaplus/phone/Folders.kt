package app.joshuaplus.phone

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.core.net.toUri
import app.tauri.annotation.InvokeArg
import java.io.File

/** Pause before a folder that is still being fetched is read again. */
private const val STILL_LOADING_MS = 500L

@InvokeArg
internal class FolderArgs {
    var bookmark = ""
}

/** The limits come from Rust, which applies the same ones on a computer. */
@InvokeArg
internal class ListArgs {
    var bookmark = ""
    var extensions = emptyArray<String>()

    /** Folders inside folders; the chosen one counts as 0. */
    var maxDepth = 0
    var maxFiles = 0
    var maxEntries = 0

    /** Give up when nothing has moved for so long. */
    var quietSecs = 0
}

@InvokeArg
internal class CopyArgs : Limits() {
    var bookmark = ""
    var path = ""
    var to = ""
}

/**
 * Folders of other apps (the phone's storage, a USB disk, a cloud drive) that
 * the user let Joshua+ read, through Android's Storage Access Framework. The
 * bookmark is the address of the folder; the permission to read it stays until
 * the user takes it back.
 */
internal class Folders(context: Context, private val documents: Documents) {
    private val files: ContentResolver = context.contentResolver

    /**
     * Ids of the files that were listed, by bookmark and path. Without it every
     * song would mean reading all the folders above it again.
     */
    private val known = mutableMapOf<Pair<String, String>, String>()

    fun pick(): Intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)

    /** Keeps the permission for what the user chose. */
    fun remember(folder: Uri): Map<String, Any> {
        files.takePersistableUriPermission(folder, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return mapOf("bookmark" to folder.toString(), "name" to nameOf(folder))
    }

    /**
     * Android's address of a folder stays the same as long as it works, so
     * there is never a new one; this only finds out whether it still does.
     */
    fun check(args: FolderArgs) {
        nameOf(open(args.bookmark))
    }

    /** [done] is called once. */
    fun list(args: ListArgs, done: (Result<List<Map<String, Any>>>) -> Unit) {
        val patience = Patience(args.quietSecs) { done(Result.failure(folderOffline())) }
        val result = runCatching { Walk(open(args.bookmark), args, patience).run() }
            .recoverCatching { throw folderMeaning(it) }
        patience.end { done(result) }
    }

    /** Several files may be on their way at the same time. [done] is called once. */
    fun copy(args: CopyArgs, done: (Result<Unit>) -> Unit) {
        val file = runCatching { find(open(args.bookmark), args) }.getOrElse { return done(Result.failure(it)) }
        documents.copy(file, File(args.to), args, done)
    }

    /** The folder behind a bookmark, if the user still lets the app read it. */
    private fun open(bookmark: String): Uri {
        val folder = bookmark.toUri()
        if (files.persistedUriPermissions.none { it.uri == folder && it.isReadPermission }) throw folderDenied()
        return folder
    }

    private fun nameOf(folder: Uri): String {
        val root = DocumentsContract.buildDocumentUriUsingTree(folder, DocumentsContract.getTreeDocumentId(folder))
        val name = try {
            files.query(root, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
        } catch (e: Exception) {
            throw folderMeaning(e)
        }
        return name ?: throw folderDenied()
    }

    private fun find(folder: Uri, args: CopyArgs): Uri {
        val id = synchronized(known) { known[args.bookmark to args.path] } ?: lookUp(folder, args)
        return DocumentsContract.buildDocumentUriUsingTree(folder, id)
    }

    /** Follows a path from folder to folder. */
    private fun lookUp(folder: Uri, args: CopyArgs): String {
        val patience = Patience(args.quietSecs) {}
        try {
            return args.path.split('/').fold(DocumentsContract.getTreeDocumentId(folder)) { parent, name ->
                children(folder, parent, patience).firstOrNull { it.name == name }?.id
                    ?: throw PhoneError("file_gone", "the file is no longer in the folder")
            }
        } catch (e: Exception) {
            throw folderMeaning(e)
        } finally {
            patience.end {}
        }
    }

    private class Entry(val id: String, val name: String, val type: String, val bytes: Long, val modified: Long, val flags: Int)

    /** What is directly inside a folder, once the other app has all of it. */
    private fun children(folder: Uri, parent: String, patience: Patience): List<Entry> {
        val address = DocumentsContract.buildChildDocumentsUriUsingTree(folder, parent)
        val columns = arrayOf(
            Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS
        )
        while (true) {
            val cursor = files.query(address, columns, null, null, null, patience.signal) ?: throw folderDenied()
            cursor.use {
                val loading = it.extras.getBoolean(DocumentsContract.EXTRA_LOADING)
                if (!loading) return generateSequence { if (it.moveToNext()) entry(it) else null }.toList()
            }
            Thread.sleep(STILL_LOADING_MS)
        }
    }

    private fun entry(row: Cursor) = Entry(
        id = row.getString(0),
        name = row.getString(1).orEmpty(),
        type = row.getString(2).orEmpty(),
        // Files that are only in the cloud do not always say.
        bytes = if (row.isNull(3)) 0 else row.getLong(3),
        modified = if (row.isNull(4)) 0 else row.getLong(4),
        flags = row.getInt(5),
    )

    /** Looks for the audio files below a folder. */
    private inner class Walk(private val folder: Uri, private val args: ListArgs, private val patience: Patience) {
        private val found = mutableListOf<Map<String, Any>>()
        private var seen = 0

        fun run(): List<Map<String, Any>> {
            synchronized(known) { known.keys.removeAll { it.first == args.bookmark } }
            // An unreadable folder inside is left out; an unreadable root is an
            // error.
            enter(DocumentsContract.getTreeDocumentId(folder), "", 0)
            return found
        }

        private fun enter(id: String, path: String, depth: Int) {
            for (entry in children(folder, id, patience)) {
                seen += 1
                patience.ifWaiting {}
                patience.moved()
                if (seen > args.maxEntries || found.size >= args.maxFiles) return
                if (entry.name.startsWith(".") || '/' in entry.name) continue
                if (entry.type != Document.MIME_TYPE_DIR) {
                    add(entry, path + entry.name)
                } else if (depth < args.maxDepth) {
                    runCatching { enter(entry.id, "$path${entry.name}/", depth + 1) }
                }
            }
        }

        private fun add(entry: Entry, path: String) {
            // A virtual document has no bytes of its own.
            if (entry.flags and Document.FLAG_VIRTUAL_DOCUMENT != 0) return
            if (File(entry.name).extension.lowercase() !in args.extensions) return
            synchronized(known) { known[args.bookmark to path] = entry.id }
            found += mapOf("path" to path, "bytes" to entry.bytes, "modifiedUnix" to maxOf(0, entry.modified / 1000))
        }
    }

    companion object {
        private fun folderDenied() = PhoneError("folder_denied", "the folder cannot be opened")

        /** A folder that is gone has to be chosen again. */
        private fun folderMeaning(error: Throwable): Throwable {
            if (error is IllegalArgumentException) return folderDenied() // what providers throw for a missing folder
            val meaning = Documents.meaning(error)
            return if (meaning is PhoneError && meaning.code == "file_gone" && error !is PhoneError) folderDenied() else meaning
        }
    }
}
