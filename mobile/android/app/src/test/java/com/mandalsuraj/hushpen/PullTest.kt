package com.mandalsuraj.hushpen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PullTest {
    @Test fun aPulledPageStaysUnderTheFingerAndThenFinishesByItself() {
        var held = true
        val pull = Pull { held }
        for (finger in listOf(0f, .1f, .48f, .3f, .4f)) assertEquals("The page is where the finger is.", finger, pull.transform(finger), .0001f)
        held = false
        assertEquals("Letting go moves nothing at once.", .4f, pull.transform(.4f), .0001f)
        val rest = (0..10).map { pull.transform(.4f + .06f * it) }
        assertEquals(1f, rest.last(), .0001f)
        val steps = rest.zipWithNext { a, b -> b - a }
        assertTrue("It only goes on, and slower toward the end: $steps", steps.all { it > 0 } && steps.zipWithNext().all { (a, b) -> b < a })
    }

    @Test fun aPageThatIsAlreadyOutStaysOut() {
        var held = true
        val pull = Pull { held }
        assertEquals(1f, pull.transform(1f), 0f)
        held = false
        assertEquals(1f, pull.transform(1f), 0f)
    }
}
