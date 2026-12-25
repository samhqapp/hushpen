package com.mandalsuraj.hushpen.share

import android.net.Uri
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import com.mandalsuraj.hushpen.PhoneApplication
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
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

    @Test fun aFileThatNoAppHandsOverSaysSoInPlainWords() = runBlocking {
        val repository = (compose.activity.application as PhoneApplication).repository
        repository.initialize()
        assertTrue("The test model is missing.", repository.verify("base-q5_1"))
        val problem = runCatching { repository.transcribeFile(Uri.parse("content://media/external/audio/media/999999"), "base-q5_1") }.exceptionOrNull()
        assertEquals("The shared file could not be opened.", problem?.message)
    }
}
