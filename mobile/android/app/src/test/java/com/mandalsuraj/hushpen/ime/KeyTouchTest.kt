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

    private fun show(screen: KeyScreen) {
        val actions = KeyboardActions(
            type = { typed += it; true }, space = {}, backspace = {}, deleteWord = {}, enter = {}, moveCursor = {}, otherKeyboards = { emptyList() }, switchTo = {},
            showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val feedback = KeyFeedback(View(RuntimeEnvironment.getApplication()))
        compose.setContent {
            val scope = rememberCoroutineScope()
            val board = remember { Board(KeyboardStyle.Light, KeyMetrics.of(2, screen), feedback, actions, scope) }
            HushpenTheme(false, KeyboardStyle.Light.controls) { KeyArea(board, NoModel, KeyboardState(), KeyboardPrefs(), EnterKey("Return", R.drawable.f7_return), {}, {}) }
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
}
