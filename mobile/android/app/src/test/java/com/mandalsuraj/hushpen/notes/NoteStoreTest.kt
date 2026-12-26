package com.mandalsuraj.hushpen.notes

import android.app.Application
import com.mandalsuraj.hushpen.data.HistoryItem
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
