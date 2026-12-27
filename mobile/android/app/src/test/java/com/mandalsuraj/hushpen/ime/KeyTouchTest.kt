package com.mandalsuraj.hushpen.ime

import android.app.Application
import android.view.View
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.HushpenTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** What a finger types when it does more than tap a letter. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h1280dp-port-xhdpi")
class KeyTouchTest {
    @get:Rule val compose = createComposeRule()
    private val typed = mutableListOf<String>()
    private val moves = mutableListOf<Int>()
    private val lines = mutableListOf<Int>()

    private fun show(screen: KeyScreen, prefs: KeyboardPrefs = KeyboardPrefs(), field: KeyField = KeyField.Text) {
        val actions = KeyboardActions(
            type = { typed += it; true }, space = { typed += " " }, backspace = {}, deleteWord = {}, enter = {},
            moveCursor = { moves += it }, moveLines = { lines += it }, otherKeyboards = { emptyList() }, switchTo = {},
            showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val feedback = KeyFeedback(View(RuntimeEnvironment.getApplication()))
        compose.setContent {
            val scope = rememberCoroutineScope()
            val board = remember { Board(KeyboardStyle.Light, KeyMetrics.of(2, screen), feedback, actions, scope) }
            board.prefs = prefs
            HushpenTheme(false, KeyboardStyle.Light.controls) { KeyArea(board, NoModel, KeyboardState(), prefs, EnterKey("Return", R.drawable.f7_return), {}, {}, field = field) }
        }
        compose.waitForIdle()
    }

    private fun center(key: String): Offset {
        val named = SemanticsMatcher("the key $key") { it.config.getOrNull(SemanticsProperties.ContentDescription) == listOf(key) }
        return compose.onNode(named).fetchSemanticsNode().boundsInRoot.center
    }

    private fun touch(block: TouchInjectionScope.() -> Unit) {
        compose.onRoot().performTouchInput(block)
        compose.waitForIdle()
    }

    @Test fun aFingerThatSlidesToTheNextLetterTypesThatOne() {
        show(KeyScreen.Phone)
        val (from, to) = center("q") to center("w")
        touch { down(from); moveTo(to); up() }
        assertEquals(listOf("w"), typed)
    }

    @Test fun urlBottomRowTypesDotSlashAndDomainOnTablet() {
        show(KeyScreen.Tablet, field = KeyField.Url)
        val keys = listOf(".", "/", ".com")
        for (key in keys) {
            val point = center(key)
            touch { down(point); up() }
        }
        assertEquals(keys, typed)
    }

    @Test fun theLastLetterOfASlideOverManyIsTheOneTyped() {
        show(KeyScreen.Phone)
        val places = listOf("q", "w", "e", "r").map(::center)
        touch { down(places[0]); places.drop(1).forEach { moveTo(it) }; up() }
        assertEquals(listOf("r"), typed)
    }

    @Test fun aSlideThatShowsOnlyWhenTheFingerLiftsCounts() {
        show(KeyScreen.Phone)
        val (from, to) = center("q") to center("w")
        touch { down(from); updatePointerTo(0, to); up() }
        assertEquals(listOf("w"), typed)
    }

    @Test fun aFingerThatRollsALittleKeepsItsLetter() {
        show(KeyScreen.Phone)
        val (from, to) = center("q") to center("w")
        touch { down(from); moveTo(from + (to - from) * .6f); up() }
        assertEquals(listOf("q"), typed)
    }

    @Test fun aQuickPullThatArrivesAsOneJumpTypesTheSign() {
        show(KeyScreen.Tablet)
        val from = center("e")
        touch { down(from); moveBy(Offset(0f, 60 * density)); up() }
        assertEquals(listOf("3"), typed)
    }

    @Test fun aSlowPullTypesTheSignOfAKeyWithoutAccents() {
        show(KeyScreen.Tablet)
        val from = center("x")
        touch { down(from); advanceEventTime(900) }
        compose.mainClock.advanceTimeBy(900)
        touch { moveBy(Offset(0f, 60 * density)); up() }
        assertEquals(listOf("-"), typed)
    }

    @Test fun onlyTheTapTypesASpaceEvenWhenADragIsReportedOnLift() {
        show(KeyScreen.Wide)
        val space = center("Space")
        touch { down(space); updatePointerTo(0, space + Offset(14f * density, 0f)); up() }
        touch { down(space); moveBy(Offset(0f, -25f * density)); up() }
        touch { down(space); moveBy(Offset(8f * density, 0f)); moveTo(space); up() }
        touch { down(space); up() }
        assertEquals(listOf(" "), typed)
        assertEquals(listOf(-1), lines)
        assertEquals(3, moves.size)
    }

    @Test fun holdActivatesWellBeforeTheConfiguredLongPressAndCancelNeverTypes() {
        show(KeyScreen.Phone, KeyboardPrefs(longPressMs = 650))
        val space = center("Space")
        touch { down(space); advanceEventTime(150) }
        compose.mainClock.advanceTimeBy(150)
        touch { up() }
        touch { down(space); cancel() }
        assertEquals(emptyList<String>(), typed)
    }

    @Test fun disabledTrackpadLeavesTheSpaceKeyAlone() {
        show(KeyScreen.Phone, KeyboardPrefs(trackpad = false))
        val space = center("Space")
        touch { down(space); moveBy(Offset(20f * density, 0f)); up() }
        assertEquals(listOf(" "), typed)
        assertEquals(emptyList<Int>(), moves)
    }

    @Test fun tabletLongPressUsesTheSameDigitAndSymbolAsPhoneHints() {
        show(KeyScreen.Tablet, KeyboardPrefs(numberHints = true, symbolHints = true))
        for (label in listOf("e", "x")) {
            val key = center(label)
            touch { down(key); advanceEventTime(450) }
            compose.mainClock.advanceTimeBy(450)
            touch { up() }
        }
        assertEquals(listOf("3", "\""), typed)
    }
}
