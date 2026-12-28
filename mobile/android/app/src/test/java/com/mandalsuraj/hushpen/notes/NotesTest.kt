package com.mandalsuraj.hushpen.notes

import com.mandalsuraj.hushpen.core.SyncNote
import com.mandalsuraj.hushpen.ime.Microphone
import com.mandalsuraj.hushpen.ime.WavWriter
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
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

@OptIn(ExperimentalCoroutinesApi::class)
class NotesTest {
    @get:Rule val folder = TemporaryFolder()

    private class Shelf(private val folder: File) : NoteShelf {
        val notes = linkedMapOf<String, Note>()
        val done = mutableSetOf<String>()
        override fun all() = notes.values.sortedByDescending { it.createdMs }
        override fun get(id: String) = notes[id]
        var full = false
        override fun put(note: Note) {
            check(!full) { "The storage is full." }
            notes[note.id] = note
        }
        override fun delete(ids: Collection<String>) = ids.forEach {
            notes.remove(it)
            audio(it).delete()
        }
        override fun audio(id: String) = File(folder, "$id.wav")
        override fun handled() = done.toSet()
        override fun handle(source: String, keep: Note?) {
            if (source in done) return
            if (keep != null) put(keep)
            done += source
        }
    }

    internal class Mirror : NoteSync {
        val rows = mutableMapOf<String, SyncNote>()
        override fun noteStoreId() = "phone"
        override suspend fun saveNoteForSync(note: Note, updatedMs: Long) {
            rows[note.syncId] = SyncNote(note.syncId, note.title, note.text, note.createdMs, updatedMs)
        }
        override suspend fun deleteNoteForSync(id: String) { rows.remove(id) }
        override suspend fun syncedNotes() = rows.values.toList()
    }

    internal class Speech : NoteSpeech {
        var label = false
        var text: suspend (File) -> String = { "Hello there." }
        var turns = listOf<Stretch>()
        var steps = 0
        var broken = false
        /** Runs between two steps of the speaker model. */
        var between: suspend () -> Unit = { }
        override suspend fun transcribe(wav: File) = text(wav)
        override suspend fun tidy(text: String) = text
        override fun canLabel() = label
        override suspend fun turns(wav: File, onStep: (Float) -> Boolean): List<Stretch>? {
            check(!broken) { "the speaker model did not start" }
            repeat(4) {
                if (!onStep(it / 4f)) return null
                steps++
                between()
            }
            return turns
        }
    }

    internal class Mic(private val ms: Int) : NoteMicrophone {
        override val level = MutableStateFlow(0f)
        override val silent = MutableStateFlow(false)
        var end: () -> Unit = { }
        var fail = false
        override suspend fun start(file: File, onEnd: () -> Unit) {
            check(!fail) { "The microphone is in use." }
            file.writeBytes(Microphone.wavHeader(0) + ByteArray(ms * 32))
            end = onEnd
        }
        var held = false
        override suspend fun pause() { calls += "pause" }
        override suspend fun unpause() {
            check(!held) { "The microphone did not start." }
            calls += "unpause"
        }
        val calls = mutableListOf<String>()
        override suspend fun stop() = Unit
    }

    private val speech = Speech()
    private val shelf by lazy { Shelf(folder.root) }
    private val services = mutableListOf<Boolean>()
    private var clock = 1_000L

    private fun TestScope.notes(mic: Mic = Mic(5_000), sync: NoteSync? = null) =
        Notes(shelf, speech, mic, backgroundScope, StandardTestDispatcher(testScheduler), { clock++ }, sync) { services += it }

    @Test fun editsKeepFieldsSyncedWhileTheSheetWasOpenThroughTheNextSync() = runTest {
        suspend fun checkEdit(title: String, body: String, expectedTitle: String, expectedBody: String) {
            val sync = Mirror()
            val notes = notes(sync = sync)
            val original = Note("id", NoteKind.Found, "Title", "Body", 10)
            shelf.put(original)
            notes.prepareSync()
            val edit = NoteEdit.changes(original.title, original.text, title, body)
            val remote = SyncNote("id", "Desktop title", "Desktop body", 10, 500)
            sync.rows["id"] = remote
            notes.mergeSync()
            if (edit != null) notes.edit(original.id, edit)
            val saved = shelf.notes.getValue("id")
            assertEquals(expectedTitle, saved.title)
            assertEquals(expectedBody, saved.text)
            assertEquals(if (edit == null) "phone" else null, saved.mirroredIn)
            notes.prepareSync()
            val sent = sync.rows.getValue("id")
            assertEquals(expectedTitle, sent.title)
            assertEquals(expectedBody, sent.body)
            if (edit == null) assertEquals(remote, sent)
        }
        checkEdit(" Local ", "Body", "Local", "Desktop body")
        checkEdit("Title", "Local", "Desktop title", "Local")
        checkEdit("Local", "New body", "Local", "New body")
        checkEdit("", "Body", "", "Desktop body")
        checkEdit("Title", "", "Desktop title", "")
        checkEdit("Title", "Body", "Desktop title", "Desktop body")
        assertNull(NoteEdit.changes("Title", "Body", " Title ", "Body"))
    }

    @Test fun editsDuringSyncKeepIncomingFieldsAcrossRetries() = runTest {
        suspend fun checkEdit(edit: NoteEdit, title: String, body: String) {
            val sync = Mirror()
            val notes = notes(sync = sync)
            shelf.put(Note("id", NoteKind.Found, "Title", "Body", 10))
            notes.prepareSync()
            notes.edit("id", edit)
            sync.rows["id"] = SyncNote("id", "Desktop title", "Desktop body", 10, 500)
            notes.mergeSync(completed = false)
            assertEquals(title, shelf.get("id")!!.title)
            assertEquals(body, shelf.get("id")!!.text)
            notes.prepareSync()
            assertEquals(title, sync.rows.getValue("id").title)
            assertEquals(body, sync.rows.getValue("id").body)
            notes.mergeSync(completed = false)
            notes.prepareSync()
            sync.rows["id"] = SyncNote("id", "Later title", "Later body", 10, 600)
            notes.mergeSync()
            notes.prepareSync()
            assertEquals(edit.title ?: "Later title", sync.rows.getValue("id").title)
            assertEquals(edit.body ?: "Later body", sync.rows.getValue("id").body)
            notes.mergeSync()
            sync.rows["id"] = SyncNote("id", "Final title", "Final body", 10, 700)
            notes.mergeSync()
            assertEquals("Final title", shelf.get("id")!!.title)
            assertEquals("Final body", shelf.get("id")!!.text)
        }
        checkEdit(NoteEdit(title = "Local"), "Local", "Desktop body")
        checkEdit(NoteEdit(body = "Local"), "Desktop title", "Local")
        checkEdit(NoteEdit(title = ""), "", "Desktop body")
        checkEdit(NoteEdit(body = ""), "Desktop title", "")
        checkEdit(NoteEdit("Local", "Both"), "Local", "Both")
    }

    @Test fun retryAfterAMirrorWriteDoesNotRestampOrDuplicateTheNote() = runTest {
        val sync = Mirror()
        val notes = notes(sync = sync)
        val row = SyncNote("id", "Title", "Body", 10, 500)
        sync.rows[row.id] = row
        shelf.put(Note(row.id, NoteKind.Found, row.title, row.body, row.createdMs))
        assertFalse(notes.prepareSync())
        notes.mergeSync()
        assertEquals(row, sync.rows.values.single())
        assertEquals("phone", shelf.all().single().mirroredIn)
    }

    @Test fun deletingAnUntrackedDraftBeforeSyncLeavesADifferentNativeNoteAlone() = runTest {
        val sync = Mirror()
        val notes = notes(sync = sync)
        val row = SyncNote("id", "Title", "Newer", 10, 500)
        sync.rows[row.id] = row
        shelf.put(Note(row.id, NoteKind.Found, "Edit", "Old", 10))
        notes.delete(listOf(row.id))
        assertEquals(row, sync.rows.values.single())
        notes.mergeSync()
        assertEquals("Newer", shelf.all().single().text)
    }

    @Test fun failedShelfWriteDoesNotLoseIncomingFieldsOrLaterEdits() = runTest {
        val sync = Mirror()
        val notes = notes(sync = sync)
        shelf.put(Note("id", NoteKind.Found, "Title", "Body", 10))
        notes.prepareSync()
        notes.edit("id", NoteEdit(title = "Local"))
        sync.rows["id"] = SyncNote("id", "Desktop", "New body", 10, 500)
        shelf.full = true
        val failure = runCatching { notes.mergeSync() }.exceptionOrNull()
        assertEquals("The storage is full.", failure?.message)
        shelf.full = false
        notes.edit("id", NoteEdit(title = "Revised"))
        notes.prepareSync()
        assertEquals("Revised", sync.rows.getValue("id").title)
        assertEquals("New body", sync.rows.getValue("id").body)
        notes.edit("id", NoteEdit(body = "Local text"))
        sync.rows["id"] = SyncNote("id", "Desktop", "Later body", 10, 600)
        notes.mergeSync()
        notes.prepareSync()
        assertEquals("Revised", sync.rows.getValue("id").title)
        assertEquals("Local text", sync.rows.getValue("id").body)
        notes.mergeSync()
        sync.rows["id"] = SyncNote("id", "After sync", "Other text", 10, 700)
        notes.mergeSync()
        assertEquals("After sync", shelf.get("id")!!.title)
        assertEquals("Other text", shelf.get("id")!!.text)
    }

    @Test fun oppositeClearsNeverSaveAnEmptyNoteInEitherOrder() = runTest {
        for (clearTitle in listOf(true, false)) for (saveFirst in listOf(true, false)) {
            val sync = Mirror()
            val notes = notes(sync = sync)
            shelf.put(Note("id", NoteKind.Found, "Title", "Body", 10))
            notes.prepareSync()
            val edit = if (clearTitle) NoteEdit(title = "") else NoteEdit(body = "")
            val row = if (clearTitle) SyncNote("id", "Title", "", 10, 500) else SyncNote("id", "", "Body", 10, 500)
            if (saveFirst) notes.edit("id", edit)
            sync.rows["id"] = row
            notes.mergeSync()
            if (saveFirst) {
                assertEquals(Notes.CLEAR_CONFLICT, shelf.get("id")!!.problem)
            } else {
                val failure = runCatching { notes.edit("id", edit) }.exceptionOrNull()
                assertEquals(NoteEdit.EMPTY, failure?.message)
            }
            assertEquals(row.title, shelf.get("id")!!.title)
            assertEquals(row.body, shelf.get("id")!!.text)
            notes.prepareSync()
            assertEquals(row, sync.rows.getValue("id"))
        }
    }

    @Test fun aRecordingIsSavedBeforeItsFirstSoundAndBecomesText() = runTest {
        val notes = notes()
        notes.record(NoteKind.Voice)
        assertEquals(NoteState.Recording, shelf.notes.values.single().state)
        assertEquals(shelf.notes.keys.single(), notes.recording.value?.id)
        notes.stop()
        runCurrent()
        val note = notes.all.value!!.single()
        assertEquals(NoteState.Done, note.state)
        assertEquals("Hello there", note.title)
        assertEquals(5_000, note.durationMs)
        assertEquals(listOf(true, false), services)
        assertNull(notes.progress.value)
    }

    @Test fun aPauseDoesNotCountAndTheRecordingGoesOn() = runTest {
        val mic = Mic(5_000)
        val notes = notes(mic)
        notes.record(NoteKind.Meeting)
        clock = 5_000
        notes.pause()
        notes.pause()
        val paused = notes.recording.value!!
        assertTrue(paused.paused)
        assertEquals(4_000, paused.lengthMs(90_000))
        clock = 60_000
        notes.unpause()
        notes.unpause()
        val again = notes.recording.value!!
        assertEquals(paused.id to false, again.id to again.paused)
        assertEquals(5_000, again.lengthMs(61_000))
        assertEquals(listOf("pause", "unpause"), mic.calls)
        assertEquals("one recording, and the app is kept alive in the pause", listOf(true), services)
    }

    @Test fun aRecordingCanBeStoppedInAPause() = runTest {
        val notes = notes()
        notes.record(NoteKind.Voice)
        notes.pause()
        notes.stop()
        runCurrent()
        assertEquals(NoteState.Done, notes.all.value!!.single().state)
        assertEquals(listOf(true, false), services)
    }

    @Test fun aMicrophoneThatDoesNotComeBackLeavesTheRecordingPaused() = runTest {
        val notes = notes(Mic(5_000).apply { held = true })
        notes.record(NoteKind.Voice)
        notes.pause()
        assertEquals("The microphone did not start.", runCatching { notes.unpause() }.exceptionOrNull()?.message)
        assertTrue(notes.recording.value!!.paused)
    }

    @Test fun nothingIsPausedWithoutARecording() = runTest {
        val mic = Mic(5_000)
        val notes = notes(mic)
        notes.pause()
        notes.unpause()
        assertNull(notes.recording.value)
        assertTrue(mic.calls.isEmpty())
    }

    @Test fun theAppIsKeptAliveUntilTheLastWord() = runTest {
        val notes = notes()
        val seen = mutableListOf<List<Boolean>>()
        val models = CompletableDeferred<Unit>()
        speech.text = {
            models.await()
            seen += services.toList()
            assertTrue(notes.busy)
            "Hello there."
        }
        notes.record(NoteKind.Voice)
        notes.stop()
        // The first is not transcribed yet, and there is no gap before the second.
        notes.record(NoteKind.Meeting)
        notes.stop()
        runCurrent()
        assertEquals(listOf(true, true), services)
        models.complete(Unit)
        runCurrent()
        assertEquals(listOf(listOf(true, true), listOf(true, true)), seen)
        assertEquals(listOf(true, true, false), services)
        assertFalse(notes.busy)
    }

    @Test fun onlyWorkKeepsTheAppAlive() = runTest {
        val notes = notes()
        notes.resume()
        runCurrent()
        assertTrue(services.isEmpty())
        notes.record(NoteKind.Voice)
        notes.discard()
        assertEquals(listOf(true, false), services)
        speech.text = { error("No speech model is on this phone.") }
        notes.record(NoteKind.Voice)
        notes.stop()
        runCurrent()
        assertEquals("a failure ends it too", listOf(true, false, true, false), services)
        notes.again(shelf.notes.keys.single())
        runCurrent()
        assertEquals("so does another try", listOf(true, false, true, false, true, false), services)
    }

    @Test fun aFullStorageDoesNotKeepTheAppAliveForever() = runTest {
        val notes = notes()
        notes.record(NoteKind.Voice)
        shelf.full = true
        assertEquals("The storage is full.", runCatching { notes.stop() }.exceptionOrNull()?.message)
        runCurrent()
        assertEquals(listOf(true, false), services)
    }

    @Test fun aLongRecordingIsReadInShortParts() = runTest {
        val notes = notes(Mic(45_000))
        val parts = mutableListOf<Long>()
        val done = mutableListOf<Float>()
        speech.text = {
            parts += Wav.durationMs(it)
            done += notes.progress.value!!.part
            "Part ${parts.size}."
        }
        notes.record(NoteKind.Voice)
        notes.stop()
        runCurrent()
        assertTrue("$parts", parts.size > 2 && parts.all { it <= 20_000 })
        assertEquals(45_000L, parts.sum())
        assertEquals(parts.indices.joinToString(" ") { "Part ${it + 1}." }, notes.all.value!!.single().text)
        assertEquals("each part adds to what is done", done.distinct().sorted(), done)
        assertEquals(listOf("${shelf.notes.keys.single()}.wav"), folder.root.list()!!.toList())
    }

    @Test fun aRecordingThatWasCutOffByTheEndOfTheAppIsPickedUp() = runTest {
        shelf.put(Note("old", NoteKind.Voice, "", "", 5, state = NoteState.Recording))
        shelf.audio("old").writeBytes(Microphone.wavHeader(0) + ByteArray(3_000 * 32))
        val notes = notes()
        notes.resume()
        runCurrent()
        assertEquals(NoteState.Done to 3_000L, notes.all.value!!.single().let { it.state to it.durationMs })
        assertEquals(listOf(true, false), services)
    }

    @Test fun aFullTwoHourMeetingSurvivesAnUnfinishedHeaderAndUsesOneShortPartAtATime() = runTest {
        val id = "long"
        shelf.put(Note(id, NoteKind.Meeting, "", "", 5, state = NoteState.Recording))
        val file = shelf.audio(id)
        val limit = Wav.bytesFor(Notes.LONGEST_MS)
        assertEquals(230_400_000L, limit)
        RandomAccessFile(file, "rw").use { output ->
            val writer = WavWriter(output, limit)
            // One short read puts the limit inside the final buffer. Simulate death before finish().
            val buffer = ByteArray(1_280)
            assertTrue(writer.append(buffer, 2))
            repeat(179_999) { assertTrue(writer.append(buffer, buffer.size)) }
            assertFalse(writer.append(buffer, buffer.size))
            assertEquals(Wav.HEADER + limit, output.length())
        }
        var heardMs = 0L
        speech.text = { part ->
            assertEquals("long-part.wav", part.name)
            assertTrue(Wav.durationMs(part) in 1L..20_000L)
            heardMs += Wav.durationMs(part)
            "Hello."
        }
        val restarted = notes()
        restarted.resume()
        runCurrent()
        val done = restarted.all.value!!.single()
        assertEquals(NoteState.Done, done.state)
        assertEquals(Notes.LONGEST_MS, done.durationMs)
        assertEquals(done.durationMs, heardMs)
        assertEquals(listOf("long.wav"), folder.root.list()!!.toList())
        val header = ByteArray(44)
        file.inputStream().use { assertEquals(44, it.read(header)) }
        assertEquals(limit.toInt(), ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN).getInt(40))
    }

    @Test fun evenAShortInterruptedRecordingIsKeptAndALateCallbackCannotEndTheNextOne() = runTest {
        val mic = Mic(400)
        val notes = notes(mic)
        notes.record(NoteKind.Voice)
        val ended = mic.end
        ended()
        runCurrent()
        assertEquals(400L, notes.all.value!!.single().durationMs)
        notes.record(NoteKind.Meeting)
        val active = notes.recording.value!!
        ended()
        notes.resume()
        runCurrent()
        assertEquals(active, notes.recording.value)
        assertEquals(NoteState.Recording, shelf.get(active.id)?.state)
        notes.discard()
    }

    @Test fun aTapByMistakeAndADiscardLeaveNothing() = runTest {
        val short = notes(Mic(200))
        short.record(NoteKind.Voice)
        short.stop()
        val notes = notes()
        notes.record(NoteKind.Voice)
        notes.discard()
        runCurrent()
        assertTrue(shelf.notes.isEmpty())
        assertTrue(folder.root.listFiles()!!.isEmpty())
    }

    @Test fun aMicrophoneThatDoesNotStartLeavesNoNoteAndSaysWhy() = runTest {
        val notes = notes(Mic(5_000).apply { fail = true })
        val problem = runCatching { notes.record(NoteKind.Voice) }.exceptionOrNull()
        assertEquals("The microphone is in use.", problem?.message)
        assertTrue(shelf.notes.isEmpty())
        assertNull(notes.recording.value)
        assertTrue(services.isEmpty())
    }

    @Test fun aRecordingThatEndsByItselfIsKept() = runTest {
        val mic = Mic(5_000)
        val notes = notes(mic)
        notes.record(NoteKind.Meeting)
        mic.end()
        runCurrent()
        assertNull(notes.recording.value)
        assertEquals(NoteState.Done, notes.all.value!!.single().state)
    }

    @Test fun aFailureKeepsTheRecordingAndCanBeTriedAgain() = runTest {
        speech.text = { error("No speech model is on this phone.") }
        val notes = notes()
        notes.record(NoteKind.Voice)
        notes.stop()
        runCurrent()
        val failed = notes.all.value!!.single()
        assertEquals(NoteState.Failed to "No speech model is on this phone.", failed.state to failed.problem)
        assertTrue(notes.audio(failed.id)!!.isFile)
        speech.text = { "Now it works." }
        notes.again(failed.id)
        runCurrent()
        assertEquals(NoteState.Done to null, notes.all.value!!.single().let { it.state to it.problem })
    }

    private suspend fun TestScope.meeting(notes: Notes): Note {
        speech.label = true
        speech.turns = listOf(Stretch(0, 0, 2_000), Stretch(1, 2_200, 4_800))
        speech.text = { if (Wav.durationMs(it) < 2_200) "Good morning." else "Hi, shall we start?" }
        notes.record(NoteKind.Meeting)
        notes.stop()
        runCurrent()
        return notes.all.value!!.single()
    }

    @Test fun aMeetingSaysWhoSaidWhatAndKeepsTheNamesWhenItIsLabeledAgain() = runTest {
        val notes = notes()
        val note = meeting(notes)
        assertEquals(listOf("Good morning.", "Hi, shall we start?"), note.lines.map { it.text })
        assertEquals(listOf(0, 1), note.speakers)
        notes.name(note.id, 1, " Ana ")
        notes.edit(note.id, NoteEdit(title = "Standup"))
        notes.again(note.id)
        runCurrent()
        val again = notes.all.value!!.single()
        assertEquals("Ana" to "Standup", again.nameOf(1) to again.title)
        assertEquals("one part file at a time, and none is left", listOf("${note.id}.wav"), folder.root.list()!!.toList())
    }

    @Test fun aMeetingWithoutTheSpeakerModelIsStillWrittenDown() = runTest {
        val notes = notes()
        notes.record(NoteKind.Meeting)
        notes.stop()
        runCurrent()
        val note = notes.all.value!!.single()
        assertEquals("Hello there.", note.text)
        assertFalse(note.labeled)
    }

    @Test fun aMeetingKeepsItsWordsWhenTheSpeakerModelFailsAndIsLabeledLater() = runTest {
        speech.broken = true
        val notes = notes()
        val plain = meeting(notes)
        assertEquals(NoteState.Done to Notes.NO_LABELS, plain.state to plain.problem)
        assertEquals("Hi, shall we start?", plain.text)
        assertTrue(plain.lines.isEmpty())
        speech.broken = false
        notes.again(plain.id)
        runCurrent()
        val labeled = notes.all.value!!.single()
        assertEquals(listOf(0, 1), labeled.speakers)
        assertNull(labeled.problem)
    }

    @Test fun aMeetingWithNoSpeechModelStillFailsWithItsReason() = runTest {
        val notes = notes()
        speech.label = true
        speech.turns = listOf(Stretch(0, 0, 2_000), Stretch(1, 2_200, 4_800))
        speech.text = { error("No speech model is on this phone.") }
        notes.record(NoteKind.Meeting)
        notes.stop()
        runCurrent()
        assertEquals(NoteState.Failed to "No speech model is on this phone.", notes.all.value!!.single().let { it.state to it.problem })
    }

    @Test fun deletingANoteStopsItsWorkAndTheNextOneIsDone() = runTest {
        val notes = notes()
        speech.between = { notes.delete(shelf.notes.values.filter { it.kind == NoteKind.Meeting }.map { it.id }) }
        speech.label = true
        notes.record(NoteKind.Meeting)
        notes.stop()
        notes.record(NoteKind.Voice)
        notes.stop()
        runCurrent()
        assertEquals("The models stop at the next window.", 1, speech.steps)
        assertEquals(listOf(NoteKind.Voice to NoteState.Done), notes.all.value!!.map { it.kind to it.state })
    }

    @Test fun whatThePersonTypesWhileItIsInWorkIsKept() = runTest {
        val notes = notes()
        speech.text = {
            notes.edit(shelf.notes.keys.single(), NoteEdit(title = "My title"))
            "Hello there."
        }
        notes.record(NoteKind.Voice)
        notes.stop()
        runCurrent()
        assertEquals("My title" to "Hello there.", notes.all.value!!.single().let { it.title to it.text })
    }

    @Test fun aFoundNoteIsKeptOnceOrPutAway() = runTest {
        val notes = notes()
        notes.keep(FoundNote("7", FoundKind.Reminder, "Call Ana", "Remind me to call Ana", 9))
        notes.putAway(FoundNote("8", FoundKind.Idea, "A cake", "Idea: a cake", 9))
        assertEquals(setOf("7", "8"), notes.handled.value)
        val kept = notes.all.value!!.single()
        assertEquals(listOf(NoteKind.Found, "Call Ana", "Remind me to call Ana", "7"), listOf(kept.kind, kept.title, kept.text, kept.source))
    }

    @Test fun aSearchLooksAtTitlesWordsAndNames() {
        val meeting = Note("1", NoteKind.Meeting, "Standup", "", 5, lines = listOf(NoteLine(0, 0, 1, "Good morning"), NoteLine(1, 1, 2, "Hi")), names = mapOf(1 to "Ana"))
        val other = Note("2", NoteKind.Voice, "Cake", "Lemons", 5)
        fun found(query: String) = Notes.matching(listOf(meeting, other), query).map { it.id }
        assertEquals(listOf("1"), found("ANA morning"))
        assertEquals(listOf("2"), found(" lemon "))
        assertEquals(listOf("1", "2"), found(" "))
        assertTrue(found("ana lemon").isEmpty())
    }

    @Test fun aSecondTapOnRecordStartsNoSecondRecording() = runTest {
        val notes = notes()
        notes.record(NoteKind.Voice)
        notes.record(NoteKind.Meeting)
        assertEquals(1, shelf.notes.size)
    }
}
