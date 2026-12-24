package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VoicePillTest {
    private fun pill(state: KeyboardState, style: KeyboardStyle) = voiceLook(state, style).onPill(style)

    @Test fun thePillIsBlueOnceItCanWriteAndGrayWithAShimmerUntilThen() = listOf(KeyboardStyle.Light, KeyboardStyle.Dark).forEach { style ->
        val ready = pill(KeyboardState(voice = Voice.Ready), style)
        assertTrue(ready.ready)
        assertEquals(style.onAction, ready.ink)
        val loading = pill(KeyboardState(voice = Voice.Loading), style)
        assertTrue(loading.loading)
        assertFalse(loading.ready || loading.on)
        assertEquals(style.waiting, loading.ink)
        val missing = pill(KeyboardState(voice = Voice.Unavailable), style)
        assertFalse(missing.loading || missing.ready)
    }

    @Test fun aRecordingShowsOverAModelThatStillLoads() {
        val look = pill(KeyboardState(phase = "listening", voice = Voice.Loading), KeyboardStyle.Light)
        assertTrue(look.on)
        assertFalse(look.loading)
    }

    @Test fun theKeyAmongTheKeysKeepsItsBlueMicrophone() =
        assertEquals(KeyboardStyle.Dark.voice, voiceLook(KeyboardState(voice = Voice.Ready), KeyboardStyle.Dark).ink)
}
