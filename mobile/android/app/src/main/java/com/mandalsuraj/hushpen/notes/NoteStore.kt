package com.mandalsuraj.hushpen.notes

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import java.io.File

/** The notes and their recordings. [audio] names the recording of a note, which may not exist. */
interface NoteShelf {
    fun all(): List<Note>
    fun get(id: String): Note?
    fun put(note: Note)
    fun delete(ids: Collection<String>)
    fun audio(id: String): File

    /** The dictations whose found note the person kept or put away. */
    fun handled(): Set<String>
    /** The first decision wins. Only Keep supplies a note, saved together with the decision. */
    fun handle(source: String, keep: Note? = null)
}

/** A database file in [folder], with the recordings beside it. */
class NoteStore(context: Context, private val folder: File = File(context.filesDir, FOLDER)) :
    SQLiteOpenHelper(context, File(folder.apply { mkdirs() }, "notes.db").path, null, 4), NoteShelf {

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            "CREATE TABLE notes (id TEXT PRIMARY KEY, kind TEXT NOT NULL, title TEXT NOT NULL, text TEXT NOT NULL, created INTEGER NOT NULL, " +
                "duration INTEGER NOT NULL, state TEXT NOT NULL, lines TEXT NOT NULL, names TEXT NOT NULL, source TEXT, problem TEXT, mirrored TEXT, remote TEXT, " +
                "title_edited_in TEXT, body_edited_in TEXT, local_only INTEGER NOT NULL DEFAULT 0)",
        )
        db.execSQL("CREATE INDEX notes_order ON notes (created DESC)")
        db.execSQL("CREATE TABLE handled (source TEXT PRIMARY KEY)")
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 2) {
            db.execSQL("ALTER TABLE notes ADD COLUMN mirrored TEXT")
            db.execSQL("ALTER TABLE notes ADD COLUMN remote TEXT")
        }
        if (oldVersion < 3) {
            db.execSQL("ALTER TABLE notes ADD COLUMN title_edited_in TEXT")
            db.execSQL("ALTER TABLE notes ADD COLUMN body_edited_in TEXT")
        }
        if (oldVersion < 4) {
            db.execSQL("ALTER TABLE notes ADD COLUMN local_only INTEGER NOT NULL DEFAULT 0")
            // Older edits to imported notes may have lost both field markers. Never guess which field to upload.
            db.execSQL(
                "UPDATE notes SET local_only = 1, remote = NULL, problem = COALESCE(problem || char(10), '') || ? " +
                    "WHERE remote IS NOT NULL AND mirrored IS NULL AND title_edited_in IS NULL AND body_edited_in IS NULL",
                arrayOf("This phone kept a local copy because it couldn’t tell which fields you edited before the update."),
            )
        }
    }

    override fun all(): List<Note> = read("ORDER BY created DESC, id")

    override fun get(id: String): Note? = read("WHERE id = ?", id).firstOrNull()

    private fun read(rest: String, vararg values: String): List<Note> =
        readableDatabase.rawQuery("SELECT id, kind, title, text, created, duration, state, lines, names, source, problem, mirrored, remote, title_edited_in, body_edited_in, local_only FROM notes $rest", values).use { rows ->
            buildList(rows.count) { while (rows.moveToNext()) add(note(rows)) }
        }

    private fun note(row: Cursor) = Note(
        id = row.getString(0), kind = NoteKind.valueOf(row.getString(1)), title = row.getString(2), text = row.getString(3), createdMs = row.getLong(4),
        durationMs = row.getLong(5), state = NoteState.valueOf(row.getString(6)), lines = decodeLines(row.getString(7)), names = decodeNames(row.getString(8)),
        source = row.getString(9), problem = row.getString(10),
        mirroredIn = row.getString(11), remoteId = row.getString(12),
        titleEditedIn = row.getString(13), bodyEditedIn = row.getString(14),
        localOnly = row.getInt(15) != 0,
    )

    override fun put(note: Note) {
        val row = ContentValues(16).apply {
            put("local_only", note.localOnly)
            put("title_edited_in", note.titleEditedIn)
            put("body_edited_in", note.bodyEditedIn)
            put("mirrored", note.mirroredIn)
            put("remote", note.remoteId)
            put("id", note.id)
            put("kind", note.kind.name)
            put("title", note.title)
            put("text", note.text)
            put("created", note.createdMs)
            put("duration", note.durationMs)
            put("state", note.state.name)
            put("lines", encodeLines(note.lines))
            put("names", encodeNames(note.names))
            put("source", note.source)
            put("problem", note.problem)
        }
        check(writableDatabase.insertWithOnConflict("notes", null, row, SQLiteDatabase.CONFLICT_REPLACE) >= 0) { "The note could not be saved." }
    }

    override fun delete(ids: Collection<String>) {
        val db = writableDatabase
        db.beginTransaction()
        try {
            ids.forEach { db.delete("notes", "id = ?", arrayOf(it)) }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        ids.forEach { audio(it).delete() }
    }

    override fun audio(id: String): File {
        require(id.isNotEmpty() && id.all { it.isLetterOrDigit() || it == '-' }) { "Bad note id." }
        return File(folder, "$id.wav")
    }

    override fun handled(): Set<String> = readableDatabase.rawQuery("SELECT source FROM handled", null).use { rows ->
        buildSet { while (rows.moveToNext()) add(rows.getString(0)) }
    }

    override fun handle(source: String, keep: Note?) {
        val db = writableDatabase
        db.beginTransaction()
        try {
            val row = ContentValues(1).apply { put("source", source) }
            val first = db.insertWithOnConflict("handled", null, row, SQLiteDatabase.CONFLICT_IGNORE) != -1L
            if (first && keep != null) put(keep)
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    companion object {
        const val FOLDER = "notes"
    }
}
