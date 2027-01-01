package com.mandalsuraj.hushpen.ime

import android.content.Intent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.NO_CLEANUP_MODEL
import com.mandalsuraj.hushpen.NO_EDIT_MODEL
import com.mandalsuraj.hushpen.NO_SPEECH_MODEL
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.selectionProblem
import com.mandalsuraj.hushpen.ui.menuConstraints
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyboardPartsTest {
    @Test fun menuMarginsCannotMakeNegativeBounds() {
        val narrow = menuConstraints(Constraints(maxWidth = 9, maxHeight = 4), 8)
        assertEquals(0, narrow.maxWidth)
        assertEquals(0, narrow.maxHeight)
        val phone = menuConstraints(Constraints(maxWidth = 320), 8)
        assertEquals(304, phone.maxWidth)
        assertFalse(phone.hasBoundedHeight)
        assertFalse(menuConstraints(Constraints(maxHeight = 320), 8).hasBoundedWidth)
    }

    @Test fun aPasteNoticeExpiresBackToRetryTranscription() = runTest {
        val state = MutableStateFlow(KeyboardState())
        assertNull(state.postNotice(this, "Speech recognition failed."))
        state.value = state.value.copy(retrySession = 7uL, retryNotice = state.value.noticed)
        assertTrue(state.value.offersRetry)
        val expiry = requireNotNull(state.postNotice(this, "Nothing to paste yet."))
        assertFalse(state.value.offersRetry)
        expiry.join()
        assertTrue(state.value.offersRetry)
        assertEquals("", state.value.notice)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun backToBackAndInterruptedNoticesKeepEachTimerAndRestoreRetry() = runTest {
        val state = MutableStateFlow(KeyboardState())
        val notices = NoticeTimer(this, state)
        notices.post("Speech recognition failed.")
        state.value = state.value.copy(retrySession = 7uL, retryNotice = state.value.noticed)
        assertTrue(state.value.offersRetry)

        notices.post(CLEANED)
        state.value = state.value.copy(canUndo = true)
        assertFalse(state.value.offersRetry)
        advanceTimeBy(3_500)
        runCurrent()
        assertEquals(CLEANED, state.value.notice)

        notices.post(CLEANED)
        advanceTimeBy(1_000)
        runCurrent()
        assertEquals("The first cleanup timer cannot clear the second notice.", CLEANED, state.value.notice)
        assertFalse(state.value.offersRetry)

        advanceTimeBy(1_500)
        runCurrent()
        notices.post("Undo is unavailable.")
        advanceTimeBy(2_500)
        runCurrent()
        assertEquals("The cancelled cleanup timer cannot clear a later notice.", "Undo is unavailable.", state.value.notice)
        assertFalse(state.value.offersRetry)

        advanceTimeBy(1_600)
        runCurrent()
        assertEquals("", state.value.notice)
        assertTrue(state.value.offersRetry)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun anEmptyCleanupFinishClearsANoticePostedDuringCleanupSoRetryReturns() = runTest {
        val state = MutableStateFlow(KeyboardState())
        val notices = NoticeTimer(this, state)
        notices.post("Speech recognition failed.")
        state.value = state.value.copy(retrySession = 7uL, retryNotice = state.value.noticed)

        notices.cancel()
        state.value = state.value.copy(cleaning = true, notice = "")
        notices.post("Select text to read aloud.")
        assertFalse(state.value.offersRetry)

        state.value = state.value.copy(cleaning = false)
        notices.clear()
        assertEquals("", state.value.notice)
        assertTrue(state.value.offersRetry)
        advanceTimeBy(5_000)
        runCurrent()
        assertEquals("", state.value.notice)
        assertTrue(state.value.offersRetry)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun anActionableNoticeKeepsItsButtonTimeBeforeRestoringRetry() = runTest {
        val state = MutableStateFlow(KeyboardState())
        val notices = NoticeTimer(this, state)
        notices.post("Speech recognition failed.")
        state.value = state.value.copy(retrySession = 7uL, retryNotice = state.value.noticed)

        notices.post(NO_CLEANUP_MODEL)
        assertFalse(state.value.offersRetry)
        advanceTimeBy(4_500)
        runCurrent()
        assertEquals(NO_CLEANUP_MODEL, state.value.notice)
        assertFalse(state.value.offersRetry)

        advanceTimeBy(8_000)
        runCurrent()
        assertEquals("", state.value.notice)
        assertTrue(state.value.offersRetry)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun cancelledCleanupShowsAtOnceAndItsControlsWaitUntilTheModelHasStopped() = runTest {
        val unloaded = CompletableDeferred<Unit>()
        val state = MutableStateFlow(KeyboardState(hasSelection = true, cleaning = true, voice = Voice.Ready))
        val blocked = listOf(ToolbarItem.Presets, ToolbarItem.Edit)
        var shown = false
        var warmed = false
        val cleanup = CleanupJob(this, state)
        cleanup.start {
            try {
                CompletableDeferred<Unit>().await()
            } finally {
                // A model that is still loading cannot be stopped midway.
                withContext(NonCancellable) { unloaded.await() }
            }
        }
        runCurrent()
        cleanup.cancel({ shown = true }) { warmed = true }
        assertTrue("The cancelled state must show without waiting for the model.", shown)
        assertFalse(state.value.cleaning)
        runCurrent()
        assertFalse("Speech must not warm while the cancelled cleanup still unloads.", warmed)
        assertFalse("A tap would be lost, so the voice keys take none.", canStart(state.value.voicePhase))
        assertEquals(VoiceLook(VoiceGlyph.Mic, shines = true), voiceLook(state.value))
        for (tool in blocked) assertTrue(tool.name, tool.waits(state.value, Panel.None))
        assertFalse(ToolbarItem.Clipboard.waits(state.value, Panel.None))
        unloaded.complete(Unit)
        runCurrent()
        assertTrue(warmed)
        assertFalse(cleanup.busy)
        assertTrue(canStart(state.value.voicePhase))
        assertEquals(VoiceLook(VoiceGlyph.Mic, filled = true), voiceLook(state.value))
        for (tool in blocked) assertFalse(tool.name, tool.waits(state.value, Panel.None))
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun theNextFieldAlsoWaitsForACancelledCleanup() = runTest {
        val unloaded = CompletableDeferred<Unit>()
        val state = MutableStateFlow(KeyboardState(cleaning = true))
        val cleanup = CleanupJob(this, state)
        cleanup.start { withContext(NonCancellable) { unloaded.await() } }
        runCurrent()
        cleanup.cancel {}
        // The field closes, which cancels once more, and another one opens.
        cleanup.cancel {}
        state.value = cleanup.carried(KeyboardState(voice = Voice.Ready))
        runCurrent()
        assertTrue("A microphone that starts by itself must not start yet.", cleanup.busy)
        assertFalse(canStart(state.value.voicePhase))
        unloaded.complete(Unit)
        runCurrent()
        assertFalse(cleanup.busy)
        assertTrue(canStart(state.value.voicePhase))
    }

    @Test fun onlyTheLatestNoticeCanRestoreTheFailedDictation() {
        val failed = KeyboardState(retrySession = 7uL, noticed = 1, retryNotice = 1, notice = "Speech recognition failed.")
        assertTrue(failed.offersRetry)
        val first = failed.copy(noticed = 2, notice = "Cleaned up.", canUndo = true)
        val next = first.copy(noticed = 3)
        assertEquals(next, next.expireNotice(first.noticed))
        assertFalse(next.offersRetry)
        assertFalse(next.copy(notice = "The cleanup took too long, so the text was kept.").offersRetry)
        assertTrue(next.expireNotice(next.noticed).offersRetry)
        assertEquals(4_000L, noticeMs(next.notice))
    }

    @Test fun aHeldKeyOffersItsAccentsWithTheLetterInItsPlace() {
        for (key in listOf("e", "E", "a", "$", ".")) {
            val choices = KeyboardLayout.choices(key)!!
            assertEquals(key, choices.items[choices.start])
            assertEquals(choices.items.size, choices.items.distinct().size)
        }
        assertNull(KeyboardLayout.choices("b"))
        val hinted = KeyboardLayout.choices("a", "@")!!
        assertEquals(listOf("@", "a"), hinted.items.subList(hinted.start, hinted.start + 2))
        assertEquals(listOf("1", "q"), KeyboardLayout.choices("q", "1")!!.items)
    }

    @Test fun accentsStayInsideTheKeyboardAndFollowTheFinger() {
        val board = Rect(0f, 0f, 393f, 300f)
        for (letter in listOf("a", "e", "o", "s", "l", "n")) {
            val choices = KeyboardLayout.choices(letter)!!
            for (left in listOf(4f, 180f, 356f)) {
                val key = Rect(left, 120f, left + 33f, 163f)
                val frame = ChoiceFrame(choices, key, board, Density(1f))
                assertTrue("$letter at $left", frame.left >= 0f && frame.left + frame.width <= board.right && frame.top >= 0f)
                choices.items.indices.forEach { index ->
                    assertEquals("$letter at $left", index, frame.at(Offset(frame.left, frame.top) + frame.center(index)))
                }
            }
            val middle = Rect(180f, 120f, 213f, 163f)
            val frame = ChoiceFrame(choices, middle, board, Density(1f))
            if (frame.left > 0f && frame.left + frame.width < board.right) {
                assertEquals("The letter itself sits over its key.", middle.center.x, frame.left + frame.center(choices.start).x, .01f)
            }
        }
    }

    @Test fun theBarSaysWhatTheVoiceDoes() {
        fun shown(phase: String, notice: String = "", passing: Boolean = true, search: Boolean = false) = strip(KeyboardState(phase = phase, notice = notice), passing, search)
        assertEquals(Strip.Tools, shown("idle"))
        assertEquals(Strip.Search, shown("idle", search = true))
        assertEquals(Strip.Listening, shown("listening", search = true))
        listOf("transcribing", "cleaning", "inserting").forEach { assertEquals(Strip.Working, shown(it)) }
        assertEquals(Strip.Cancelled, shown("cancelled"))
        assertEquals(Strip.Inserted, shown("done"))
        assertEquals("The tools come back after a while.", Strip.Tools, shown("done", passing = false))
        assertEquals(Strip.Notice, shown("failed", "ENGINE_NO_SPEECH"))
        assertEquals("A failure without a text still says so.", Strip.Notice, shown("failed"))
        assertEquals(Strip.Notice, shown("idle", NO_MICROPHONE))
        assertEquals(Strip.Tools, shown("idle", "30 seconds left."))
    }

    @Test fun theRetryStaysWhileTheRecordingCanBeUsed() {
        val failed = KeyboardState(phase = "failed", retrySession = 7uL)
        assertEquals(Strip.Notice, strip(failed, passing = false, search = false))
        assertEquals(Strip.Tools, strip(failed.copy(retrySession = null), passing = false, search = false))
        assertEquals(Strip.Tools, strip(failed.copy(canDictate = false), passing = false, search = false))
    }

    @Test fun noticesAreSentencesAndTheAppOpensOnlyWhereItHelps() {
        assertEquals("No speech heard", barNotice("ENGINE_NO_SPEECH"))
        assertEquals("Dictation failed", barNotice("SOME_NEW_CODE"))
        assertEquals("The connection closed", barNotice("detail=DOWNLOAD_FAILED: the connection closed"))
        assertNull(barNotice(" "))
        assertEquals(DownloadService.OPEN_MODELS, pageFor(NO_SPEECH_MODEL))
        assertEquals(DownloadService.OPEN_MODELS, pageFor(NO_EDIT_MODEL))
        assertEquals(Intent.ACTION_MAIN, pageFor(NO_MICROPHONE))
        assertEquals("As the core sends it.", MainActivity.OPEN_READ_ALOUD, pageFor("detail=Download this voice first."))
        assertEquals("Download a voice model in Hushpen", barNotice("detail=Download this voice first."))
        assertNull(pageFor("ENGINE_NO_SPEECH"))
        assertTrue("A button stays longer than a plain notice.", noticeMs(NO_EDIT_MODEL) > noticeMs("ENGINE_NO_SPEECH"))
        assertEquals("Loading the speech model", voiceState(KeyboardState(voice = Voice.Loading)))
        assertEquals("Loading the speech model", voiceState(KeyboardState(phase = "transcribing", voice = Voice.Loading)))
        assertEquals("Off in password fields", voiceState(KeyboardState(canDictate = false)))
    }

    @Test fun theReasonOfAFailureStaysInFrontOfTheBareCode() {
        fun more(code: String, shown: String) = KeyboardViewModel.saysMore(code, shown)
        assertFalse(more("ENGINE_CRASHED", "detail=dictation timed out"))
        assertFalse(more("CAPTURE_FAILED", "Microphone capture failed."))
        assertFalse(more("INSERT_NO_RECEIPT", "The selection changed, so nothing was replaced."))
        assertTrue("Without a reason the code still says that it failed.", more("ENGINE_CRASHED", ""))
        assertTrue("A countdown is no reason.", more("ENGINE_CRASHED", "30 seconds left."))
        assertTrue(more("INSERT_NO_RECEIPT", "Text cleanup failed."))
    }

    @Test fun aSelectedPasswordIsNeitherSpokenNorEdited() {
        val password = KeyboardState(hasSelection = true, canDictate = false)
        for (tool in listOf(ToolbarItem.ReadAloud, ToolbarItem.Edit)) {
            assertTrue(tool.enabled(password.copy(canDictate = true)))
            assertFalse(tool.enabled(password))
        }
        assertTrue("What already speaks can be stopped there.", ToolbarItem.ReadAloud.enabled(password.copy(speaking = true)))
    }

    @Test fun theCleanupToolCleansSelectedTextAndOtherwiseShowsThePresets() {
        val selected = KeyboardState(hasSelection = true)
        assertTrue(cleansSelection(selected, Panel.None))
        assertFalse("Without a selection it shows the presets.", cleansSelection(KeyboardState(), Panel.None))
        assertFalse("A password stays as it is.", cleansSelection(selected.copy(canDictate = false), Panel.None))
        assertFalse("It closes the open presets.", cleansSelection(selected, Panel.Presets))
    }

    @Test fun aCleanupOfSelectedTextShowsItsStepsAndItsResult() {
        val works = KeyboardState(hasSelection = true, cleaning = true)
        assertFalse("The voice keys wait.", canStart(works.voicePhase))
        assertTrue(canStart(KeyboardState().voicePhase))
        for (phase in listOf("idle", "done", "cancelled", "failed")) assertEquals(Strip.Working, strip(works.copy(phase = phase), passing = false, search = false))
        assertEquals("Cleaning up", voiceState(works))
        assertEquals("The microphone cannot start meanwhile.", VoiceGlyph.Busy, voiceLook(works).glyph)
        assertEquals("Cleaned up", barNotice(CLEANED))
        assertEquals("Cleaning up", voiceState(works.copy(part = 1, parts = 1)))
        assertEquals("Cleaning up, 2 of 5", voiceState(works.copy(part = 2, parts = 5)))
        assertEquals(CLEANED, cleanedNotice(kept = 0, parts = 5))
        assertEquals("Cleaned up. 1 of 5 parts stayed as it was", barNotice(cleanedNotice(kept = 1, parts = 5)))
        assertEquals("Cleaned up. 2 of 5 parts stayed as they were", barNotice(cleanedNotice(kept = 2, parts = 5)))
        assertEquals(Strip.Notice, strip(KeyboardState(notice = CLEANED), passing = true, search = false))
    }

    @Test fun onlyAFinishedCleanupReplacesTheSelectedText() {
        assertNull(selectionProblem("used", here = true, installed = true))
        val missing = selectionProblem("unavailable", here = true, installed = false)!!
        assertEquals("Download a cleanup model in Hushpen", barNotice(missing))
        assertEquals("The notice has a button to the models.", DownloadService.OPEN_MODELS, pageFor(missing))
        assertNull("Another computer has its own models.", pageFor(selectionProblem("unavailable", here = false, installed = true)!!))
        for (outcome in listOf("unavailable", "guard_rejected", "timeout", "error")) assertTrue(outcome, selectionProblem(outcome, here = true, installed = true)!!.endsWith("so the text was kept."))
        assertEquals("This cleanup model reads English only, so the text was kept", barNotice(selectionProblem("unavailable", here = true, installed = true, otherLanguage = true)!!))
    }

    @Test fun theSearchTypesIntoItsFieldAndNeverIntoTheApp() {
        var text = ""
        var closed = false
        val editor = KeyboardActions(
            type = { error("typed into the app") }, space = { error("space in the app") }, backspace = { error("deleted in the app") }, deleteWord = { error("deleted in the app") },
            enter = { error("sent in the app") }, moveCursor = { error("moved in the app") }, otherKeyboards = { emptyList() }, switchTo = {}, showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val search = editor.into({ text }, { text = it }, { closed = true })
        "red".forEach { search.type(it.toString()) }
        search.space()
        search.type("🍎")
        assertEquals("red 🍎", text)
        search.backspace()
        assertEquals("An emoji goes in one press.", "red ", text)
        search.deleteWord()
        search.backspace()
        assertEquals("", text)
        search.moveCursor(1)
        search.enter()
        assertTrue(closed)
    }

    @Test fun theClipboardSaysWhenItClears() {
        assertEquals("Clips are deleted after 30 days or when there are more than 200. Pinned ones stay. Copied passwords are never kept.", clipRule(30, 200))
        assertTrue(clipRule(1, 50).startsWith("Clips are deleted after 1 day or when"))
        assertTrue(clipRule(0, 500).startsWith("Clips are deleted when there are more than 500."))
    }

    @Test fun keysGrowWithEachStepOnEveryScreen() {
        for (screen in KeyScreen.entries) {
            val rows = (0 until KeyboardPrefs.HeightSteps).map { KeyMetrics.of(it, screen).rowHeight }
            assertEquals(rows.sorted().distinct(), rows)
        }
        assertEquals(listOf(54f, 40f, 64f, 72f), KeyScreen.entries.map { KeyMetrics.of(2, it).rowHeight.value })
        for (screen in listOf(KeyScreen.Tablet, KeyScreen.Wide)) {
            val small = KeyMetrics.of(2, screen, 600)
            val large = KeyMetrics.of(2, screen, 1316)
            assertTrue(small.gap < large.gap && small.side < large.side && small.radius < large.radius)
            assertTrue(small.rowHeight < large.rowHeight && small.size("a").value < large.size("a").value)
        }
    }

    @Test fun eachScreenGetsItsOwnRows() {
        assertEquals(KeyScreen.Phone, KeyScreen.of(tablet = false, widthDp = 411, heightDp = 914))
        assertEquals(KeyScreen.Short, KeyScreen.of(tablet = false, widthDp = 914, heightDp = 411))
        assertEquals(KeyScreen.Tablet, KeyScreen.of(tablet = true, widthDp = 823, heightDp = 1316))
        assertEquals(KeyScreen.Wide, KeyScreen.of(tablet = true, widthDp = 1316, heightDp = 823))
        assertEquals(KeyScreen.Phone, KeyScreen.of(tablet = true, widthDp = 420, heightDp = 823))
        assertEquals(KeyScreen.Short, KeyScreen.of(tablet = true, widthDp = 900, heightDp = 410))
    }
}
