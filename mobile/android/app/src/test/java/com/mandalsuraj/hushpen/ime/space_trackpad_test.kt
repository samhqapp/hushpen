package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SpaceTrackpadTest {
    private val pad = SpaceTrackpad(0)

    @Test fun shortTapAndSmallDriftDoNotActivate() {
        assertEquals(0, pad.move(4f, -3f, 134))
        assertEquals(1L, pad.remaining)
        assertFalse(pad.active)
    }

    @Test fun holdStartsAt135msEvenWithoutHorizontalTravel() {
        assertEquals(135L, pad.remaining)
        assertEquals(0, pad.move(0f, 0f, 135))
        assertTrue(pad.active)
        assertEquals(1, pad.move(7f, 0f, 185))
    }

    @Test fun quickDragUsesTheFirstSampleAndLatchesEvenWhenReturningToStart() {
        assertEquals(-1, pad.move(-7f, 0f, 8))
        assertTrue(pad.active)
        assertEquals(1, pad.move(0f, 0f, 80))
        assertTrue(pad.active)
    }

    @Test fun fastSwipeAcceleratesSmoothlyAndStopsAtThreeTimesBaseSpeed() {
        fun swipe(ms: Long) = SpaceTrackpad(0).run {
            hold()
            move(70f, 0f, 135L + ms)
        }
        assertEquals(10, swipe(400))
        assertEquals(20, swipe(100))
        assertEquals(30, swipe(50))
        assertEquals(30, swipe(1))
    }

    @Test fun subPixelStepsAddUpAndReversalDiscardsTheOldRemainder() {
        pad.hold()
        val moved = (1..104).sumOf { pad.move(it / 8f, 0f, 135L + it * 4) }
        assertEquals(1, moved)
        assertEquals(-1, pad.move(6f, 0f, 600))
    }

    @Test fun verticalMotionUsesLinesAndIgnoresSidewaysDrift() {
        assertEquals(0, pad.move(1f, -10f, 10))
        assertTrue(pad.active)
        assertEquals(-2, pad.move(2f, -49f, 50))
        assertTrue(pad.vertical)
        assertEquals(1, pad.move(2f, -25f, 90))
        assertEquals(1, pad.move(9f, -24f, 150))
        assertFalse(pad.vertical)
    }
}
