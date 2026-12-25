package com.mandalsuraj.hushpen.ime.clipboard

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import java.io.File

internal class ClipboardStore(context: Context, val folder: File = folder(context)) :
    SQLiteOpenHelper(context, File(folder.apply { mkdirs() }, "clipboard.db").path, null, 1) {

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            "CREATE TABLE clips (id INTEGER PRIMARY KEY AUTOINCREMENT, hash TEXT NOT NULL UNIQUE, text TEXT, " +
                "file TEXT, mime TEXT, pinned INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL)",
        )
        db.execSQL("CREATE INDEX clips_order ON clips (pinned DESC, created DESC)")
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit

    fun page(offset: Int, limit: Int): List<Clip> = readableDatabase.rawQuery(
        "SELECT id, substr(text, 1, ${ClipPolicy.PREVIEW_CHARS}), file, mime, pinned, created FROM clips " +
            "ORDER BY pinned DESC, created DESC, id DESC LIMIT ? OFFSET ?",
        arrayOf(limit.toString(), offset.toString()),
    ).use { rows ->
        val clips = ArrayList<Clip>(rows.count)
        while (rows.moveToNext()) {
            clips += Clip(rows.getLong(0), rows.getString(1).orEmpty(), rows.getString(2), rows.getString(3), rows.getInt(4) != 0, rows.getLong(5))
        }
        clips
    }

    fun text(id: Long): String? = readableDatabase.rawQuery("SELECT text FROM clips WHERE id = ?", arrayOf(id.toString()))
        .use { if (it.moveToFirst()) it.getString(0) else null }

    fun has(hash: String): Boolean = readableDatabase.rawQuery("SELECT 1 FROM clips WHERE hash = ?", arrayOf(hash)).use { it.moveToFirst() }

    fun put(hash: String, text: String?, file: String?, mime: String?, now: Long) {
        val db = writableDatabase
        val bump = ContentValues(1).apply { put("created", now) }
        if (db.update("clips", bump, "hash = ?", arrayOf(hash)) > 0) return
        db.insert("clips", null, ContentValues(5).apply {
            put("hash", hash)
            put("text", text)
            put("file", file)
            put("mime", mime)
            put("created", now)
        })
    }

    fun setPinned(id: Long, pinned: Boolean) {
        writableDatabase.update("clips", ContentValues(1).apply { put("pinned", if (pinned) 1 else 0) }, "id = ?", arrayOf(id.toString()))
    }

    fun meta(): List<ClipMeta> = readableDatabase.rawQuery("SELECT id, pinned, created FROM clips", null).use { rows ->
        val all = ArrayList<ClipMeta>(rows.count)
        while (rows.moveToNext()) all += ClipMeta(rows.getLong(0), rows.getInt(1) != 0, rows.getLong(2))
        all
    }

    fun delete(ids: List<Long>) {
        if (ids.isEmpty()) return
        val db = writableDatabase
        db.beginTransaction()
        try {
            for (chunk in ids.chunked(200)) {
                val list = chunk.joinToString(",")
                db.rawQuery("SELECT file FROM clips WHERE id IN ($list) AND file IS NOT NULL", null).use { rows ->
                    while (rows.moveToNext()) remove(rows.getString(0))
                }
                db.execSQL("DELETE FROM clips WHERE id IN ($list)")
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun clear(keepPinned: Boolean) = delete(meta().filter { !keepPinned || !it.pinned }.map { it.id })

    fun image(name: String) = File(folder, name)

    fun thumb(name: String) = File(folder, "$name.thumb.jpg")

    private fun remove(name: String) {
        image(name).delete()
        thumb(name).delete()
    }

    companion object {
        fun folder(context: Context) = File(context.filesDir, "clipboard")
    }
}
