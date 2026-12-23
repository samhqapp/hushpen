package com.mandalsuraj.hushpen.share

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import org.junit.Rule
import org.junit.Test

class ShareSmokeTest {
    @get:Rule val compose = createAndroidComposeRule<ShareActivity>()

    @Test fun aShareWithoutAudioSaysSoAndCloses() {
        compose.onNodeWithText("Transcribe audio").assertIsDisplayed()
        compose.onNodeWithText("No audio file was shared.").assertIsDisplayed()
        compose.onNodeWithText("Done").assertIsDisplayed()
    }
}
