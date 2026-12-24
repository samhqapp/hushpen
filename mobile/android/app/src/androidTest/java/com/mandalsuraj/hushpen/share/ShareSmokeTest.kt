package com.mandalsuraj.hushpen.share

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Rule
import org.junit.Test

class ShareSmokeTest {
    @get:Rule val compose = createAndroidComposeRule<ShareActivity>()

    @Test fun aShareWithoutAudioSaysSoAndCloses() {
        compose.onNodeWithText("Transcribe Audio").assertIsDisplayed()
        compose.onNodeWithText("No audio file was shared.").assertIsDisplayed()
        // The rule cannot name a page that is gone already.
        val page = compose.activity
        compose.onNodeWithContentDescription("Close").performClick()
        compose.waitUntil(5_000) { page.isFinishing }
    }
}
