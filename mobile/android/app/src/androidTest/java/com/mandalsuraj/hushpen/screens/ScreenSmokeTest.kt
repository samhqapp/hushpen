package com.mandalsuraj.hushpen.screens

import android.content.Intent
import android.os.Build
import android.view.WindowInsets
import android.webkit.WebView
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.espresso.Espresso.onView
import androidx.test.espresso.Espresso.pressBack
import androidx.test.espresso.assertion.ViewAssertions.matches
import androidx.test.espresso.matcher.ViewMatchers.isAssignableFrom
import androidx.test.espresso.matcher.ViewMatchers.isDisplayed
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.download.DownloadService
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class ScreenSmokeTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun navigationAndSettingsRemainAvailableWithoutDownloadedModels() {
        if (Build.VERSION.SDK_INT >= 35) {
            val keyboard = compose.onNodeWithText("Try it").assertIsDisplayed().fetchSemanticsNode()
            val systemTop = compose.runOnIdle {
                checkNotNull(compose.activity.window.decorView.rootWindowInsets).getInsets(WindowInsets.Type.systemBars()).top
            }
            assertTrue("Home must stay below the system bars.", keyboard.boundsInWindow.top >= systemTop)
        }
        compose.onNodeWithText("Settings").performScrollTo().performClick()
        compose.onNodeWithText("Uses a downloaded cleanup model. Choose one in Models.").performScrollTo().assertIsDisplayed()
        val haptics = compose.onNodeWithText("Live text").performScrollTo()
        val before = haptics.fetchSemanticsNode().config[SemanticsProperties.ToggleableState]
        haptics.performClick()
        compose.waitUntil(5_000) { haptics.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] != before }
        haptics.performClick()
        compose.waitUntil(5_000) { haptics.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == before }
        compose.onNodeWithText("Open-source licenses").performScrollTo().performClick()
        onView(isAssignableFrom(WebView::class.java)).check(matches(isDisplayed())).check { view, problem ->
            if (problem != null) throw problem
            if (Build.VERSION.SDK_INT >= 35) {
                val web = checkNotNull(view)
                val location = IntArray(2)
                web.getLocationOnScreen(location)
                val systemTop = checkNotNull(web.rootWindowInsets).getInsets(WindowInsets.Type.systemBars()).top
                assertTrue("Licenses must stay below the system bars.", location[1] >= systemTop)
            }
        }
        pressBack()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Models").performScrollTo().performClick()
        compose.onNodeWithText("Speech to Text").assertIsDisplayed()
        compose.onNodeWithContentDescription("Refresh").assertIsDisplayed()
        compose.waitUntil(15_000) {
            compose.onAllNodesWithText("Parakeet", substring = true).fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test fun homeHasATestFieldAndTheSetupGuideUntilTheKeyboardIsReady() {
        compose.onNodeWithTag("home.try").performScrollTo().performTextInput("hello")
        compose.onNodeWithText("hello").assertIsDisplayed()
        compose.onNodeWithText("Clear").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("hello").fetchSemanticsNodes().isEmpty() }
        val setup = compose.onAllNodesWithTag("home.setup").fetchSemanticsNodes().isNotEmpty()
        val steps = compose.onAllNodesWithText("Switch to Hushpen").fetchSemanticsNodes().isNotEmpty()
        assertTrue("The guide and its steps show together.", setup == steps)
    }

    @Test fun theKeyboardGearOpensKeyboardSettingsOnceAndBackLeaves() {
        repeat(2) {
            send(MainActivity.OPEN_KEYBOARD_SETTINGS)
            compose.waitUntil(5_000) { compose.onAllNodesWithText("Size and layout").fetchSemanticsNodes().isNotEmpty() }
        }
        compose.onNodeWithText("Reset toolbar").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Clear recent emoji").performScrollTo().assertIsDisplayed()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Size and layout").fetchSemanticsNodes().isEmpty() }
        send(DownloadService.OPEN_MODELS)
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Speech to Text").fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun aColdGearLaunchStartsOnKeyboardSettings() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), MainActivity::class.java)
            .setAction(MainActivity.OPEN_KEYBOARD_SETTINGS)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        ActivityScenario.launch<MainActivity>(intent).use {
            compose.waitUntil(5_000) { compose.onAllNodesWithText("Size and layout").fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithContentDescription("Back").performClick()
            compose.waitUntil(5_000) { compose.onAllNodesWithText("Size and layout").fetchSemanticsNodes().isEmpty() }
            compose.onNodeWithText("Hushpen").assertIsDisplayed()
        }
    }

    private fun send(action: String) = compose.runOnUiThread {
        compose.activity.startActivity(
            Intent(compose.activity, MainActivity::class.java).setAction(action)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
    }

    @Test fun backPopsToTheScreenBelowWithoutStackingCopies() {
        compose.onNodeWithText("Settings").performScrollTo().performClick()
        compose.onNodeWithText("Dictionary").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitUntil(5_000) { compose.onAllNodesWithText("Open-source licenses").fetchSemanticsNodes().isNotEmpty() }
        compose.runOnIdle { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.onNodeWithText("Hushpen").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Settings").performScrollTo().performClick()
        compose.runOnIdle { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.onNodeWithText("Hushpen").performScrollTo().assertIsDisplayed()
    }
}
