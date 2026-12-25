package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VoicePillTest {
    @Test fun theMicrophoneIsBlueOnceItCanWriteAndGrayWithAShimmerUntilThen() = listOf(KeyboardStyle.Light, KeyboardStyle.Dark).forEach { style ->
        val ready = voiceLook(KeyboardState(voice = Voice.Ready), style)
        assertEquals(style.tint, ready.ink)
        assertFalse(ready.loading || ready.on)
        val loading = voiceLook(KeyboardState(voice = Voice.Loading), style)
        assertEquals(style.waiting, loading.ink)
        assertTrue(loading.loading)
        assertFalse(loading.on)
        assertFalse(voiceLook(KeyboardState(voice = Voice.Unavailable), style).loading)
    }

    @Test fun aRecordingShowsOverAModelThatStillLoads() {
        val look = voiceLook(KeyboardState(phase = "listening", voice = Voice.Loading), KeyboardStyle.Light)
        assertTrue(look.on)
        assertFalse(look.loading)
    }
}
