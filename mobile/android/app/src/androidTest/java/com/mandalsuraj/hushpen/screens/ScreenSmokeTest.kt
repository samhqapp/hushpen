package com.mandalsuraj.hushpen.screens

import android.app.UiAutomation
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import android.view.KeyEvent
import android.view.View
import android.webkit.WebView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.espresso.Espresso.onView
import androidx.test.espresso.Espresso.pressBack
import androidx.test.espresso.assertion.ViewAssertions.matches
import androidx.test.espresso.matcher.ViewMatchers.isAssignableFrom
import androidx.test.espresso.matcher.ViewMatchers.isDisplayed
import androidx.test.platform.app.InstrumentationRegistry
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.skipTheFirstLaunch
import com.mandalsuraj.hushpen.ui.BarRow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test

/** The app's pages on a phone: the tabs, the way back, and the pages other parts of Android open. */
class ScreenSmokeTest {
    companion object {
        @BeforeClass @JvmStatic fun before() = skipTheFirstLaunch()
    }

    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    private fun tab(name: String) = compose.onNode(hasText(name) and SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab))
    private fun row(title: String) = compose.onNode(hasText(title) and hasClickAction() and !SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab))
    private fun shows(text: String) = compose.waitUntil("\"$text\" is on the page", 10_000) { compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun gone(text: String) = compose.waitUntil("\"$text\" is gone", 10_000) { compose.onAllNodesWithText(text).fetchSemanticsNodes().isEmpty() }
    private fun back() = compose.onNodeWithContentDescription("Back").performClick()
    private val field = hasText("Search") and SemanticsMatcher.keyIsDefined(SemanticsProperties.EditableText)
    private fun search() = compose.onNode(field)
    private fun insets(view: View) = checkNotNull(ViewCompat.getRootWindowInsets(view))
    private fun barEnd() = with(compose.density) { BarRow.toPx() } + compose.runOnIdle {
        insets(compose.activity.window.decorView).getInsets(WindowInsetsCompat.Type.statusBars()).top
    }

    /** Scrolls to a row, and on until no bar covers it: a covered row takes no tap. Returns once the row stands still. */
    private fun reach(title: String): SemanticsNodeInteraction {
        val row = row(title).performScrollTo()
        fun place() = row.fetchSemanticsNode().boundsInRoot
        val top = compose.onAllNodes(field).fetchSemanticsNodes().firstOrNull()?.boundsInRoot?.bottom ?: barEnd()
        val bottom = tab("Home").fetchSemanticsNode().boundsInRoot.top
        val covered = (place().bottom - bottom).coerceAtLeast(0f) + (place().top - top).coerceAtMost(0f)
        if (covered != 0f) compose.onNode(hasScrollAction() and hasAnyDescendant(hasText(title))).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, covered) }
        compose.waitUntil("\"$title\" stands still", 10_000) {
            val before = place()
            SystemClock.sleep(150)
            place() == before
        }
        return row
    }

    @Test fun theTabKeyWalksThroughAPageAndTheFocusIsNeverUnderABar() {
        val keys = InstrumentationRegistry.getInstrumentation()
        tab("Settings").performClick()
        shows("Keep History")
        val inPage = isFocused() and !SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
        val top = barEnd()
        val bottom = tab("Home").fetchSemanticsNode().boundsInRoot.top
        val seen = mutableSetOf<Int>()
        try {
            repeat(40) {
                keys.sendKeyDownUpSync(KeyEvent.KEYCODE_TAB)
                compose.waitForIdle()
                compose.onAllNodes(inPage).fetchSemanticsNodes().firstOrNull()?.let { node ->
                    val box = node.boundsInRoot
                    // The search field stays below the bar while the rows go under it.
                    val clear = if (SemanticsProperties.EditableText in node.config) top else search().fetchSemanticsNode().boundsInRoot.bottom
                    assertTrue("${node.config.getOrNull(SemanticsProperties.Text)} is at ${box.top} to ${box.bottom}, the bars leave $clear to $bottom", box.top >= clear && box.bottom <= bottom)
                    seen += node.id
                }
            }
        } finally {
            keys.setInTouchMode(true)
        }
        assertTrue("The Tab key must reach the rows of the page, but it reached ${seen.size}.", seen.size > 12)
    }

    /** With a keyboard on the tablet Android gives each new page a focus. In the search field it would open the on-screen keyboard. */
    @Test fun aPageOpensWithNothingInFocusUntilTheTabKeyIsPressed() {
        val keys = InstrumentationRegistry.getInstrumentation()
        keys.setInTouchMode(false)
        try {
            for (page in listOf("Settings", "Home")) {
                tab(page).performClick()
                compose.waitForIdle()
                compose.onAllNodes(isFocused()).assertCountEquals(0)
            }
            keys.sendKeyDownUpSync(KeyEvent.KEYCODE_TAB)
            compose.waitForIdle()
            compose.onAllNodes(isFocused()).assertCountEquals(1)
        } finally {
            keys.setInTouchMode(true)
        }
    }

    @Test fun navigationAndSettingsRemainAvailableWithoutDownloadedModels() {
        if (Build.VERSION.SDK_INT >= 35) {
            val title = compose.onNode(hasText("Home") and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).assertIsDisplayed().fetchSemanticsNode()
            val systemTop = compose.runOnIdle {
                insets(compose.activity.window.decorView).getInsets(WindowInsetsCompat.Type.systemBars()).top
            }
            assertTrue("Home must stay below the system bars.", title.boundsInWindow.top >= systemTop)
        }
        tab("Settings").performClick()
        val rules = reach("Tidy with Rules")
        val before = rules.fetchSemanticsNode().config[SemanticsProperties.ToggleableState]
        rules.performClick()
        compose.waitUntil(5_000) { rules.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] != before }
        rules.performClick()
        compose.waitUntil(5_000) { rules.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == before }
        reach("Open-Source Licenses").performClick()
        onView(isAssignableFrom(WebView::class.java)).check(matches(isDisplayed())).check { view, problem ->
            if (problem != null) throw problem
            if (Build.VERSION.SDK_INT >= 35) {
                val web = checkNotNull(view)
                val location = IntArray(2)
                web.getLocationOnScreen(location)
                val systemTop = insets(web).getInsets(WindowInsetsCompat.Type.systemBars()).top
                assertTrue("Licenses must stay below the system bars.", location[1] >= systemTop)
            }
        }
        pressBack()
        reach("Models").performClick()
        shows("Speech to text")
        compose.onNodeWithContentDescription("Refresh").assertIsDisplayed()
        compose.waitUntil(15_000) {
            compose.onAllNodesWithText("Parakeet", substring = true).fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test fun homeHasATestFieldAndTheSetupGuideUntilTheKeyboardIsReady() {
        compose.onNodeWithTag("home.more").performClick()
        compose.onNodeWithTag("home.try").performScrollTo().performTextInput("hello")
        // The page makes room while the on-screen keyboard slides in, and a tap must not fall into that.
        compose.waitUntil("the keyboard is up", 10_000) { insets(compose.activity.window.decorView).isVisible(WindowInsetsCompat.Type.ime()) }
        compose.onNodeWithText("hello").assertIsDisplayed()
        row("Clear").performScrollTo().performClick()
        gone("hello")
        compose.onNodeWithContentDescription("Close").performClick()
        gone("Try It")
        val setup = compose.onAllNodesWithTag("home.setup").fetchSemanticsNodes().isNotEmpty()
        val steps = compose.onAllNodes(hasClickAction() and hasAnyAncestor(hasTestTag("home.setup"))).fetchSemanticsNodes().isNotEmpty()
        assertEquals("The guide and its steps show together.", setup, steps)
    }

    @Test fun theKeyboardGearOpensKeyboardSettingsOnceAndBackLeadsToSettings() {
        repeat(2) {
            send(MainActivity.OPEN_KEYBOARD_SETTINGS)
            shows("Size and Layout")
        }
        compose.onNodeWithText("Reset Toolbar").performScrollTo().assertIsDisplayed()
        reach("Advanced").performClick()
        compose.onNodeWithText("Clear Recent Emoji").performScrollTo().assertIsDisplayed()
        back()
        gone("Size and Layout")
        tab("Settings").assertIsSelected()
        row("Keyboard Settings").assertIsDisplayed()
        send(DownloadService.OPEN_MODELS)
        shows("Speech to text")
    }

    @Test fun aColdGearLaunchStartsOnKeyboardSettings() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), MainActivity::class.java)
            .setAction(MainActivity.OPEN_KEYBOARD_SETTINGS)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        ActivityScenario.launch<MainActivity>(intent).use {
            shows("Size and Layout")
            back()
            gone("Size and Layout")
            row("Keyboard Settings").assertIsDisplayed()
        }
    }

    private fun send(action: String) = compose.runOnUiThread {
        compose.activity.startActivity(
            Intent(compose.activity, MainActivity::class.java).setAction(action)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
    }

    @Test fun backPopsToThePageBelowWithoutStackingCopies() {
        tab("Settings").performClick()
        reach("Dictionary").performClick()
        gone("Keep History")
        back()
        shows("Keep History")
        compose.runOnIdle { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.onNodeWithTag("home.more").assertIsDisplayed()
        tab("Settings").performClick()
        compose.runOnIdle { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.onNodeWithTag("home.more").assertIsDisplayed()
    }

    @Test fun aTabKeepsItsPageAndASecondTapGoesToItsFirstPage() {
        tab("Settings").performClick()
        reach("Dictation").performClick()
        shows("Live Text")
        tab("Stats").performClick()
        gone("Live Text")
        tab("Settings").performClick()
        shows("Live Text")
        tab("Settings").performClick()
        gone("Live Text")
        shows("Keep History")
    }

    @Test fun aSearchTakesThePlaceOfTheTitleUntilItsCrossOrTheWayBackClosesIt() {
        tab("Settings").performClick()
        shows("Keep History")
        val title = hasText("Settings") and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)
        fun titles(count: Int) = compose.waitUntil("$count titles", 10_000) { compose.onAllNodes(title).fetchSemanticsNodes().size == count }
        fun place() = search().fetchSemanticsNode().boundsInRoot
        val below = place()
        val head = compose.onNode(title).fetchSemanticsNode().boundsInRoot
        search().performClick()
        titles(0)
        assertTrue("The field is at ${place().top}, the title was at ${head.top}.", place().bottom <= head.top)
        search().performTextInput("live text")
        gone("Keep History")
        compose.onNodeWithContentDescription("Close the search").performClick()
        shows("Keep History")
        titles(1)
        assertEquals(below, place())
        search().performClick()
        titles(0)
        compose.runOnIdle { compose.activity.onBackPressedDispatcher.onBackPressed() }
        titles(1)
        tab("Settings").assertIsSelected()
    }

    @Test fun aTurnKeepsTheCursorAndTheKeyboard() {
        val device = InstrumentationRegistry.getInstrumentation().uiAutomation
        fun orientation() = compose.activity.resources.configuration.orientation
        fun keyboard() = compose.waitUntil("the keyboard is up", 10_000) { insets(compose.activity.window.decorView).isVisible(WindowInsetsCompat.Type.ime()) }
        tab("Settings").performClick()
        search().performClick()
        keyboard()
        val before = orientation()
        try {
            assertTrue(device.setRotation(UiAutomation.ROTATION_FREEZE_90))
            compose.waitUntil("the screen is turned", 10_000) { orientation() != before }
            keyboard()
            search().assertIsFocused().performTextInput("live text")
            shows("Live Text")
        } finally {
            device.setRotation(UiAutomation.ROTATION_FREEZE_0)
            device.setRotation(UiAutomation.ROTATION_UNFREEZE)
        }
    }

    @Test fun settingsSearchFindsNoSync() {
        tab("Settings").performClick()
        search().performTextInput("sync")
        gone("Keep History")
        gone("Remote Devices")
    }

    @Test fun remoteDevicesOffersNoSync() {
        tab("Settings").performClick()
        search().performTextInput("computer")
        row("Remote Devices").performClick()
        shows("Use a Computer")
        compose.onAllNodesWithText("sync", substring = true, ignoreCase = true).assertCountEquals(0)
    }

    @Test fun theSearchFindsRowsOfOtherPagesAndTheyWorkThere() {
        tab("Settings").performClick()
        search().performTextInput("live text")
        gone("Keep History")
        val live = row("Live Text")
        val before = live.fetchSemanticsNode().config[SemanticsProperties.ToggleableState]
        live.performClick()
        compose.waitUntil(5_000) { live.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] != before }
        live.performClick()
        compose.waitUntil(5_000) { live.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == before }
    }
}
