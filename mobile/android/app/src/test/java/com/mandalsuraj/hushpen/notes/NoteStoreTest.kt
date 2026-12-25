package com.mandalsuraj.hushpen.notes

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class NoteStoreTest {
    @get:Rule val folder = TemporaryFolder()
    private fun store() = NoteStore(RuntimeEnvironment.getApplication(), folder.root)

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
}
