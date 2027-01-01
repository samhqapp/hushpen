package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VoicePillTest {
    @Test fun theMicrophoneIsFilledOnceItCanWriteAndEmptyWithALightOverItUntilThen() {
        for (voice in listOf(Voice.Ready, Voice.Remote)) assertEquals(VoiceLook(VoiceGlyph.Mic, filled = true), voiceLook(KeyboardState(voice = voice)))
        for (voice in listOf(Voice.Cold, Voice.Downloading, Voice.Loading, Voice.Unavailable)) assertEquals(VoiceLook(VoiceGlyph.Mic, shines = true), voiceLook(KeyboardState(voice = voice)))
    }

    @Test fun aRecordingShowsOverAModelThatStillLoads() {
        assertEquals(VoiceLook(VoiceGlyph.Check), voiceLook(KeyboardState(phase = "listening", voice = Voice.Loading)))
    }

    @Test fun inAPasswordFieldTheMicrophoneIsFaintAndStill() {
        val look = voiceLook(KeyboardState(voice = Voice.Ready, canDictate = false))
        assertTrue(look.off)
        assertFalse(look.shines || look.filled)
    }
}
