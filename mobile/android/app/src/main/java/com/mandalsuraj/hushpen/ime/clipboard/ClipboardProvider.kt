package com.mandalsuraj.hushpen.ime.clipboard

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import com.mandalsuraj.hushpen.ime.Stickers
import java.io.File
import java.io.FileNotFoundException

/** Hands one copied picture, sticker or GIF to the app it is pasted into. Nothing else in the app's folders has a name it serves. */
class ClipboardProvider : ContentProvider() {
    override fun onCreate() = true

    override fun getType(uri: Uri): String? = file(uri)?.let { type(it.name) }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val file = file(uri)?.takeIf { mode == "r" } ?: throw FileNotFoundException(uri.toString())
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? {
        val file = file(uri) ?: return null
        val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(columns, 1).apply {
            addRow(columns.map { column ->
                when (column) {
                    OpenableColumns.DISPLAY_NAME -> file.name
                    OpenableColumns.SIZE -> file.length()
                    else -> null
                }
            })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0

    private fun file(uri: Uri): File? {
        val name = uri.lastPathSegment?.takeIf(::valid) ?: return null
        val app = context ?: return null
        val folder = when {
            name.startsWith("stk-") -> Stickers.folder(app)
            passing(name) -> gifs(app)
            else -> ClipboardStore.folder(app)
        }
        return File(folder, name).takeIf(File::isFile)
    }

    companion object {
        private val Name = Regex("(img|stk|gif)-[0-9a-f]{32}\\.(png|gif|webp|heic|jpg)")

        fun valid(name: String) = Name.matches(name)

        /** Where the other app reads this picture. */
        fun uri(context: Context, file: File): Uri = Uri.Builder().scheme("content").authority("${context.packageName}.clipboard").appendPath(file.name).build()

        /** A GIF of the search on its way to an app. KLIPY lets nobody keep one, so the clipboard history leaves it out. */
        fun passing(name: String) = name.startsWith("gif-") && valid(name)

        fun gifs(context: Context) = File(context.cacheDir, "gif")

        fun type(name: String) = when (name.substringAfterLast('.')) {
            "png" -> "image/png"
            "gif" -> "image/gif"
            "webp" -> "image/webp"
            "heic" -> "image/heic"
            else -> "image/jpeg"
        }
    }
}
