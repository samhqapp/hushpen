package com.mandalsuraj.hushpen.notes

import android.app.Application
import android.database.sqlite.SQLiteDatabase
import com.mandalsuraj.hushpen.core.SyncNote
import com.mandalsuraj.hushpen.core.SyncPhase
import com.mandalsuraj.hushpen.core.SyncStatus
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.notes.NotesTest.Mirror
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@OptIn(ExperimentalCoroutinesApi::class)
class NoteStoreTest {
    @get:Rule val folder = TemporaryFolder()
    private fun store() = NoteStore(RuntimeEnvironment.getApplication(), folder.root)
    private fun TestScope.notes(store: NoteStore, speech: NoteSpeech = NotesTest.Speech()) =
        Notes(store, speech, NotesTest.Mic(5_000), backgroundScope, StandardTestDispatcher(testScheduler))

    private fun TestScope.connected(db: NoteStore, sync: Mirror) =
        Notes(db, NotesTest.Speech(), NotesTest.Mic(5000), backgroundScope, StandardTestDispatcher(testScheduler), sync = sync)

    @Test fun upgradingAnExistingShelfKeepsItsNotesAndHandledDictations() = runTest {
        SQLiteDatabase.openOrCreateDatabase(folder.root.resolve("notes.db"), null).use { db ->
            db.execSQL("CREATE TABLE notes (id TEXT PRIMARY KEY, kind TEXT, title TEXT, text TEXT, created INTEGER, duration INTEGER, state TEXT, lines TEXT, names TEXT, source TEXT, problem TEXT)")
            db.execSQL("CREATE TABLE handled (source TEXT PRIMARY KEY)")
            db.execSQL("INSERT INTO handled VALUES ('old')")
            db.execSQL("INSERT INTO notes VALUES ('one','Found','Title','Body',5,0,'Done','[]','{}','old',NULL)")
            db.version = 1
        }
        store().use { db ->
            val sync = Mirror()
            connected(db, sync).prepareSync()
            assertEquals("Body", sync.rows.getValue("one").body)
            assertEquals("old", db.all().single().source)
            assertEquals(setOf("old"), db.handled())
        }
    }

    @Test fun upgradingVersionTwoSeparatesAnUntrackedDesktopEditFromANewNote() = runTest {
        SQLiteDatabase.openOrCreateDatabase(folder.root.resolve("notes.db"), null).use { db ->
            db.execSQL("CREATE TABLE notes (id TEXT PRIMARY KEY, kind TEXT, title TEXT, text TEXT, created INTEGER, duration INTEGER, state TEXT, lines TEXT, names TEXT, source TEXT, problem TEXT, mirrored TEXT, remote TEXT)")
            db.execSQL("CREATE TABLE handled (source TEXT PRIMARY KEY)")
            db.execSQL("INSERT INTO notes VALUES ('a','Found','Edit','Body',5,0,'Done','[]','{}',NULL,'Warning',NULL,'desktop')")
            db.execSQL("INSERT INTO notes VALUES ('b','Found','New','Body',6,0,'Done','[]','{}',NULL,NULL,NULL,NULL)")
            db.version = 2
        }
        val sync = Mirror()
        store().use { db ->
            connected(db, sync).syncNow { SyncStatus(SyncPhase.SYNCED, "", false, null) }
            assertEquals(setOf("b"), sync.rows.keys)
            val recovered = db.get("a")!!
            assertTrue(recovered.localOnly)
            assertTrue(recovered.problem!!.startsWith("Warning\n"))
            assertEquals("Edit", recovered.title)
        }
    }

    @Test fun versionTwoPhoneEditSurvivesUpgradeAndRestart() = runTest {
        SQLiteDatabase.openOrCreateDatabase(folder.root.resolve("notes.db"), null).use { db ->
            db.execSQL("CREATE TABLE notes (id TEXT PRIMARY KEY, kind TEXT, title TEXT, text TEXT, created INTEGER, duration INTEGER, state TEXT, lines TEXT, names TEXT, source TEXT, problem TEXT, mirrored TEXT, remote TEXT)")
            db.execSQL("CREATE TABLE handled (source TEXT PRIMARY KEY)")
            db.execSQL("INSERT INTO notes VALUES ('a','Meeting','Phone','Old',5,10,'Done','[]','{}',NULL,'Warning',NULL,NULL)")
            db.execSQL("INSERT INTO notes VALUES ('b','Found','New','Body',6,0,'Done','[]','{}',NULL,NULL,NULL,NULL)")
            db.version = 2
        }
        store().use { db ->
            assertEquals(2, db.all().size)
            db.audio("a").writeText("audio")
        }
        checkPhoneRecovery()
    }

    @Test fun alreadyUpgradedPhoneEditSurvivesRestart() = runTest {
        store().use { db ->
            db.put(Note("a", NoteKind.Meeting, "Phone", "Old", 5, problem = "Warning"))
            db.audio("a").writeText("audio")
            db.put(Note("b", NoteKind.Found, "New", "Body", 6))
            assertEquals(4, db.readableDatabase.version)
        }
        checkPhoneRecovery()
    }

    private suspend fun TestScope.checkPhoneRecovery() {
        val sync = Mirror()
        val native = SyncNote("a", "Original", "Newer", 5, 200)
        sync.rows["a"] = native
        val synced = SyncStatus(SyncPhase.SYNCED, "", false, null)
        store().use { db ->
            connected(db, sync).syncNow {
                assertEquals(native, sync.rows["a"])
                assertEquals("Body", sync.rows.getValue("b").body)
                synced
            }
        }
        store().use { db ->
            val notes = connected(db, sync)
            notes.syncNow { synced }
            assertEquals(3, db.all().size)
            val draft = db.get("a")!!
            assertTrue(draft.localOnly)
            assertTrue(draft.problem!!.startsWith("Warning\n"))
            assertEquals("Phone", draft.title)
            assertEquals("Old", draft.text)
            assertEquals("audio", db.audio(draft.id).readText())
            val live = db.all().single { it.remoteId == "a" }
            assertFalse(live.id == draft.id)
            assertEquals("Newer", live.text)
            notes.edit(draft.id, NoteEdit(body = "Private"))
            notes.syncNow { synced }
            assertEquals(native, sync.rows["a"])
            notes.edit(live.id, NoteEdit(title = "Public"))
            notes.syncNow { synced }
            assertEquals("Public", sync.rows.getValue("a").title)
            assertEquals("Newer", sync.rows.getValue("a").body)
            assertEquals("Private", db.get(draft.id)!!.text)
            notes.delete(listOf(draft.id))
            assertEquals(setOf("a", "b"), sync.rows.keys)
        }
    }

    @Test fun existingNotesAndLocalChangesRoundTripWithoutCopyingUnfinishedRecordings() = runTest {
        val sync = Mirror()
        store().use { db ->
            db.put(meeting)
            db.put(Note("text", NoteKind.Found, "First", "Body", 20))
            val notes = connected(db, sync)
            notes.prepareSync()
            assertEquals(setOf("text"), sync.rows.keys)
            notes.edit("text", NoteEdit("Edited", "New body"))
            notes.prepareSync()
            assertEquals("New body", sync.rows.getValue("text").body)
            assertEquals("Edited", sync.rows.getValue("text").title)
            notes.delete(listOf("text"))
            assertTrue(sync.rows.isEmpty())
            notes.mergeSync()
            assertEquals(listOf(meeting), notes.all.value)
        }
    }

    @Test fun incomingRowsKeepTheirIdsAfterRestartAndUpdateTheVisibleList() = runTest {
        val sync = Mirror()
        val row = SyncNote("../desktop", "Title", "First", 100, 200)
        sync.rows[row.id] = row
        val id = store().use { db ->
            val notes = connected(db, sync)
            notes.mergeSync()
            notes.all.value!!.single().id
        }
        store().use { db ->
            val notes = connected(db, sync)
            sync.rows[row.id] = row.copy(body = "Second")
            notes.prepareSync()
            notes.mergeSync()
            assertEquals("Second", notes.all.value!!.single().text)
            assertEquals(id, notes.all.value!!.single().id)
            notes.edit(id, NoteEdit("Local", "Pending"))
            notes.mergeSync()
            notes.prepareSync()
            assertEquals("Pending", sync.rows.values.single().body)
            notes.mergeSync() // This edit reached the other device before deletion.
            sync.rows.clear()
            notes.mergeSync()
            assertTrue(notes.all.value!!.isEmpty())
            assertNull(db.get(id))
        }
    }

    @Test fun retryPullsTheDesktopWinnerBeforeStampingAnEditAfterReopen() = runTest {
        val phone = Mirror()
        val desktop = Mirror()
        val original = SyncNote("id", "Title", "Body", 10, 100)
        val synced = SyncStatus(SyncPhase.SYNCED, "", false, null)
        for (title in listOf(true, false)) for (clear in listOf(false, true)) {
            val edit = if (title) NoteEdit(title = if (clear) "" else "Local") else NoteEdit(body = if (clear) "" else "Local")
            val other = if (clear) "" else "Desktop"
            val remote = if (title) original.copy(body = other, updatedMs = 200) else original.copy(title = other, updatedMs = 200)
            desktop.rows["id"] = remote
            phone.rows["id"] = original
            store().use { db ->
                db.put(Note("id", NoteKind.Found, "Title", "Body", 10, mirroredIn = "phone"))
                val notes = connected(db, phone)
                notes.syncNow {
                    notes.edit("id", edit)
                    SyncStatus(SyncPhase.OFFLINE, "", true, null)
                }
                assertEquals(original, phone.rows["id"])
            }
            store().use { db ->
                val notes = connected(db, phone)
                var rounds = 0
                notes.syncNow {
                    val local = phone.rows.getValue("id")
                    if (rounds++ == 0) assertEquals(original, local)
                    val winner = maxOf(local, desktop.rows.getValue("id"), compareBy { it.updatedMs })
                    phone.rows["id"] = winner
                    desktop.rows["id"] = winner
                    synced
                }
                val saved = db.get("id")!!
                val expectedTitle = if (clear) remote.title else edit.title ?: remote.title
                val expectedBody = if (clear) remote.body else edit.body ?: remote.body
                assertEquals(expectedTitle, saved.title)
                assertEquals(expectedBody, saved.text)
                assertEquals(expectedTitle, desktop.rows.getValue("id").title)
                assertEquals(expectedBody, desktop.rows.getValue("id").body)
                assertEquals(if (clear) Notes.CLEAR_CONFLICT else null, saved.problem)
                assertEquals(if (clear) 1 else 2, rounds)
                assertNull(saved.titleEditedIn)
                assertNull(saved.bodyEditedIn)
            }
        }
    }

    @Test fun deletionKeepsPendingEditsAndAudioOnlyOnThePhoneAcrossUpgradeAndRetry() = runTest {
        val sync = Mirror()
        SQLiteDatabase.openOrCreateDatabase(folder.root.resolve("notes.db"), null).use { db ->
            db.execSQL("CREATE TABLE notes (id TEXT PRIMARY KEY, kind TEXT, title TEXT, text TEXT, created INTEGER, duration INTEGER, state TEXT, lines TEXT, names TEXT, source TEXT, problem TEXT, mirrored TEXT, remote TEXT, title_edited_in TEXT, body_edited_in TEXT)")
            db.execSQL("CREATE TABLE handled (source TEXT PRIMARY KEY)")
            db.execSQL("INSERT INTO notes VALUES ('a','Meeting','Local','Body',5,10,'Done','[]','{}',NULL,NULL,NULL,'desktop','phone',NULL)")
            db.version = 3
        }
        val synced = SyncStatus(SyncPhase.SYNCED, "", false, null)
        store().use { db ->
            val notes = connected(db, sync)
            db.audio("a").writeText("audio")
            db.put(Note("b", NoteKind.Found, "Title", "Body", 10, mirroredIn = "phone"))
            sync.rows["b"] = SyncNote("b", "Title", "Body", 10, 100)
            db.put(Note("c", NoteKind.Found, "Prepared", "Edit", 10, mirroredIn = "phone", bodyEditedIn = "phone"))
            db.put(Note("new", NoteKind.Found, "New", "Text", 20))
            notes.syncNow {
                assertFalse("desktop" in sync.rows)
                notes.edit("b", NoteEdit(body = "Edited"))
                sync.rows.remove("b")
                SyncStatus(SyncPhase.PARTIAL, "", true, null)
            }
            assertEquals(setOf("new"), sync.rows.keys)
        }
        store().use { db ->
            val notes = connected(db, sync)
            notes.syncNow { synced }
            assertEquals("Local", db.get("a")!!.title)
            assertEquals("audio", db.audio("a").readText())
            assertEquals("Edited", db.get("b")!!.text)
            assertEquals("Edit", db.get("c")!!.text)
            for (id in listOf("a", "b", "c")) {
                assertTrue(db.get(id)!!.localOnly)
                assertEquals(Notes.DELETE_CONFLICT, db.get(id)!!.problem)
            }
            notes.edit("a", NoteEdit(body = "More"))
            notes.syncNow { synced }
            assertEquals("More", db.get("a")!!.text)
            assertEquals(setOf("new"), sync.rows.keys)
        }
    }

    @Test fun retryAfterRestartMergesCommittedPagesBeforeWritingTheMirror() = runTest {
        val sync = Mirror()
        store().use { db ->
            val notes = connected(db, sync)
            db.put(Note("a", NoteKind.Found, "Title", "Body", 10))
            db.put(Note("b", NoteKind.Found, "Title", "Body", 20))
            notes.prepareSync()
            notes.edit("a", NoteEdit(title = "Local"))
            notes.edit("b", NoteEdit(body = "Local"))
            sync.rows["a"] = SyncNote("a", "Remote", "New body", 10, 500)
            sync.rows["b"] = SyncNote("b", "New title", "Remote", 20, 500)
            // The app stops before mergeSync can read either row.
        }
        store().use { db ->
            val notes = connected(db, sync)
            notes.prepareSync()
            assertEquals("Local", sync.rows.getValue("a").title)
            assertEquals("New body", sync.rows.getValue("a").body)
            assertEquals("New title", sync.rows.getValue("b").title)
            assertEquals("Local", sync.rows.getValue("b").body)
            notes.mergeSync()
            assertEquals("New body", db.get("a")!!.text)
            assertEquals("New title", db.get("b")!!.title)
        }
    }

    @Test fun aTitleChangeKeepsAudioAndTimedSpeakers() = runTest {
        val sync = Mirror()
        store().use { db ->
            val done = meeting.copy(state = NoteState.Done)
            db.put(done)
            db.audio(done.id).writeText("audio")
            val notes = connected(db, sync)
            notes.prepareSync()
            sync.rows[done.id] = sync.rows.getValue(done.id).copy(title = "Remote")
            notes.mergeSync()
            assertEquals(done.copy(title = "Remote", mirroredIn = "phone"), notes.all.value!!.single())
            assertEquals("audio", db.audio(done.id).readText())
        }
    }

    @Test fun aPausedMeetingRecoversOnceAndExportsTheEditedNamesAfterAnotherRestart() = runTest {
        val id = store().use { db ->
            val notes = notes(db)
            notes.record(NoteKind.Meeting)
            notes.pause()
            db.all().single().id.also { db.audio(it).appendBytes(byteArrayOf(1)) }
        }
        var calls = 0
        val speech = NotesTest.Speech().apply {
            label = true
            turns = listOf(Stretch(4, 0, 2_000), Stretch(7, 2_200, 5_000))
            text = { if (++calls == 1) "Hello." else "Hi." }
        }
        store().use { db ->
            val restarted = notes(db, speech)
            restarted.resume()
            runCurrent()
            val recovered = restarted.all.value!!.single()
            assertEquals(id, recovered.id)
            assertEquals(NoteState.Done, recovered.state)
            assertEquals(5_000L, recovered.durationMs)
            assertEquals(Wav.HEADER + Wav.bytesFor(5_000), db.audio(id).length())
            assertEquals("Speaker 1: Hello.\n\nSpeaker 2: Hi.", recovered.plain())
            restarted.name(id, 0, " Ana ")
            restarted.name(id, 1, "小美")
        }
        store().use { db ->
            val restarted = notes(db, speech)
            restarted.resume()
            runCurrent()
            assertEquals(2, calls)
            assertEquals("Ana: Hello.\n\n小美: Hi.", restarted.all.value!!.single().plain())
            restarted.name(id, 0, " ")
            assertEquals("Speaker 1: Hello.\n\n小美: Hi.", db.get(id)!!.plain())
        }
    }

    private val meeting = Note(
        "a", NoteKind.Meeting, "It's \"Ana\"", "Hi.\n\nHello.", 5, 9_000, NoteState.Failed,
        listOf(NoteLine(0, 0, 1_000, "Hi, 'Tom' \u2026"), NoteLine(1, 1_000, 2_000, "\u4F60\u597D")), mapOf(0 to "Tom", 1 to "\u5C0F\u7F8E"), null, "No space.",
    )

    @Test fun aNoteComesBackAsItWasAfterTheAppStartsAgain() {
        store().use { it.put(meeting) }
        store().use {
            assertEquals(meeting, it.get("a"))
            it.put(meeting.copy(state = NoteState.Done, problem = null))
            assertEquals(NoteState.Done, it.all().single().state)
        }
    }

    @Test fun theNewestIsFirstAndADeleteTakesTheRecordingToo() = store().use {
        it.put(meeting)
        it.put(meeting.copy(id = "b", createdMs = 7))
        assertEquals(listOf("b", "a"), it.all().map(Note::id))
        it.audio("a").writeBytes(ByteArray(100))
        it.delete(listOf("a"))
        assertNull(it.get("a"))
        assertFalse(it.audio("a").exists())
        assertEquals(listOf("b"), it.all().map(Note::id))
    }

    @Test fun handledDictationsAreRemembered() {
        store().use {
            it.handle("7")
            it.handle("7")
        }
        store().use { assertEquals(setOf("7"), it.handled()) }
    }

    @Test fun suggestionsStayPendingUntilKeptAndTheFirstDecisionSurvivesRestart() = runTest {
        val history = listOf(
            "Remind me to call Ana.",
            "Note to self, take the train.",
            "Action items: check the dates.",
            "The action item is to send the draft.",
            "We discussed the action items yesterday.",
        ).mapIndexed { index, text -> HistoryItem(index.toString(), text, "", 5, 2_000, null) }
        store().use { db ->
            val notes = notes(db)
            notes.resume()
            runCurrent()
            val pending = Notes.found(history, notes.handled.value)
            assertEquals(listOf(FoundKind.Reminder, FoundKind.Note, FoundKind.Meeting, FoundKind.Meeting), pending.map { it.kind })
            assertTrue(db.all().isEmpty())
            assertTrue(db.handled().isEmpty())
            notes.putAway(pending[1])
            notes.keep(pending[1]) // A stale tap after dismissal.
            assertTrue(db.all().isEmpty())
            notes.keep(pending[0])
            notes.keep(pending[0])
            assertEquals(history[0].text, db.all().single().text)
        }
        store().use { db ->
            val notes = notes(db)
            notes.resume()
            runCurrent()
            val kept = notes.all.value!!.single()
            assertEquals(NoteKind.Found, kept.kind)
            assertEquals("0", kept.source)
            assertEquals(listOf("2", "3"), Notes.found(history, notes.handled.value).map { it.id })
            notes.delete(listOf(kept.id))
            notes.keep(NoteFinder.find(history.first())!!)
            assertTrue(db.all().isEmpty())
        }
    }

    @Test fun aFailedKeepLeavesTheSuggestionPending() = runTest {
        val found = FoundNote("42", FoundKind.Note, "Train", "Note to self, take the train.", 1)
        store().use { db ->
            db.writableDatabase.execSQL("CREATE TEMP TRIGGER fail_save BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT, 'full'); END")
            assertTrue(runCatching { notes(db).keep(found) }.isFailure)
        }
        store().use { db ->
            assertTrue(db.handled().isEmpty())
            assertTrue(db.all().isEmpty())
            notes(db).keep(found)
            assertEquals(setOf(found.id), db.handled())
            assertEquals(found.id, db.all().single().source)
        }
    }
}
