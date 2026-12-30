package com.mandalsuraj.hushpen.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class FrameStepsTest {
    @Test fun allStepsStartAtTheSameMoments() {
        assertEquals(100L, untilStep(1_000, 100))
        assertEquals(1L, untilStep(1_099, 100))
        assertEquals(1_200L, 1_116 + untilStep(1_116, 100))
    }
}
