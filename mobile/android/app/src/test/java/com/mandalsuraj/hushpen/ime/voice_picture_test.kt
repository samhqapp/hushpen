package com.mandalsuraj.hushpen.ime

import android.app.Application
import android.graphics.Bitmap
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import com.mandalsuraj.hushpen.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The voice pictures and the icons of the bar, drawn and measured. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class)
class VoicePictureTest {
    private val density = Density(3f)

    private fun VoiceMotion.speak(seconds: Float, loud: Float) = repeat((seconds * 60).toInt()) { advance(1 / 60f, loud) }

    /** How much of the picture is covered, 0 to 1. */
    private fun ink(motion: VoiceMotion, picture: VoicePicture): Float {
        val pixels = pixels(motion, picture, 168 * 3, 30 * 3)
        return pixels.sumOf { it ushr 24 } / 255f / pixels.size
    }

    private fun pixels(motion: VoiceMotion, picture: VoicePicture, wide: Int, high: Int): IntArray {
        val bitmap = Bitmap.createBitmap(wide, high, Bitmap.Config.ARGB_8888)
        CanvasDrawScope().draw(density, LayoutDirection.Ltr, Canvas(bitmap.asImageBitmap()), Size(wide.toFloat(), high.toFloat())) { with(motion) { draw(picture, Color.Black) } }
        return IntArray(wide * high).also { bitmap.getPixels(it, 0, wide, 0, 0, wide, high) }
    }

    @Test fun aLoudVoiceFillsTheRoomOfAPhoneAndOfATablet() {
        // What is left between the clock and the check mark in dp.
        val rooms = mapOf(235 to 40, 570 to 41)
        for ((wide, high) in rooms) for (picture in VoicePicture.entries) {
            val w = wide * 3; val h = high * 3
            val seen = BooleanArray(w * h)
            // Over a second, because the waves move.
            val motion = VoiceMotion().apply { speak(4f, 1f) }
            repeat(60) {
                motion.speak(1 / 60f, 1f)
                pixels(motion, picture, w, h).forEachIndexed { at, pixel -> if (pixel ushr 24 > 12) seen[at] = true }
            }
            val columns = (0 until w).count { x -> (0 until h).any { seen[it * w + x] } } / w.toFloat()
            val rows = (0 until h).count { y -> (0 until w).any { seen[y * w + it] } } / h.toFloat()
            // The gaps between the bars count as empty.
            val drawn = if (picture == VoicePicture.Pulse || picture == VoicePicture.Bars) .5f else .9f
            val least = drawn * minOf(1f, high * picture.widest / wide)
            assertTrue("$picture takes $columns of the width of $wide dp", columns >= least)
            assertTrue("$picture takes $rows of the height of $high dp", rows >= .7f)
        }
    }

    @Test fun everyPictureGrowsWithTheVoiceAndIsCalmInSilence() {
        for (picture in VoicePicture.entries) {
            val quiet = ink(VoiceMotion().apply { speak(4f, 0f) }, picture)
            val loud = ink(VoiceMotion().apply { speak(4f, 1f) }, picture)
            val after = ink(VoiceMotion().apply { speak(4f, 1f); speak(5f, 0f) }, picture)
            assertTrue("$picture shows something in silence: $quiet", quiet > 0)
            assertTrue("$picture is calm in silence: $quiet and $loud", quiet < loud / 2)
            assertTrue("$picture calms down: $after and $loud", after < loud / 2)
            assertTrue("$picture stands still with a shape", ink(VoiceMotion().apply { still() }, picture) > quiet)
        }
    }

    @Test fun theLevelFollowsTheVoiceAtOnceAndSurvivesAPause() {
        val motion = VoiceMotion()
        motion.speak(.1f, 1f)
        assertTrue("${motion.level}", motion.level > .9f)
        val time = motion.time
        motion.advance(600f, 1f)
        assertEquals("A closed keyboard goes on from where it was.", time + .1f, motion.time, .01f)
        motion.speak(1f, 0f)
        assertTrue("${motion.level}", motion.level < .05f)
        assertEquals(0f, motion.before(500), 0f)
    }

    @Test fun theHumOfARoomIsSilenceAndSpeechIsNot() {
        assertEquals(0f, heard(.1f), 0f)
        assertTrue(heard(.7f) > .7f)
        assertEquals(1f, heard(1f), 0f)
        val voice = (0..1200).map { madeUpVoice(it / 60f) }
        assertTrue(voice.all { it in 0f..1f })
        assertTrue("The made-up voice speaks and pauses.", voice.max() > .8f && voice.count { it < .05f } > 60)
    }

    @Test fun theIconsOfTheBarStandOnOneLineAndHaveOneSize() {
        val context = RuntimeEnvironment.getApplication()
        val side = 230 // ten pixels for each dp of a 23 dp icon
        val icons = ToolbarItem.entries.associate { it.name to it.icon } + mapOf("Gear" to R.drawable.f7_gear_alt, "Empty microphone" to R.drawable.f7_mic, "Filled microphone" to R.drawable.bar_mic_fill)
        for ((name, icon) in icons) {
            val bitmap = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
            ContextCompat.getDrawable(context, icon)!!.apply { setBounds(0, 0, side, side) }.draw(android.graphics.Canvas(bitmap))
            val hit = (0 until side * side).filter { bitmap.getPixel(it % side, it / side) ushr 24 > 127 }
            val left = hit.minOf { it % side }; val right = hit.maxOf { it % side } + 1
            val top = hit.first() / side; val bottom = hit.last() / side + 1
            assertEquals("$name stands in the middle", side / 2f, (left + right) / 2f, 5f)
            assertEquals("$name stands on the line", side / 2f, (top + bottom) / 2f, 5f)
            val size = maxOf(right - left, bottom - top) / 10f
            assertTrue("$name is $size dp big", size in 17.5f..21.5f)
        }
    }

    @Test fun theToolsOfTheBarAreEvenlyApartFromTheGearToTheMicrophone() {
        // A small phone, a phone, its one-handed keyboard, and a tablet in both directions.
        for (width in listOf(346.dp, 397.dp, 313.dp, 772.dp, 1270.dp)) for (tools in 3..9) {
            val step = toolStep(width, tools)
            val icons = listOf(22.dp) + List(tools) { toolLead(step) + step * (it + .5f) } + (width - 22.dp)
            for ((one, next) in icons.zipWithNext()) assertEquals("$tools tools on $width", step.value, (next - one).value, .01f)
            assertTrue("The icons never touch.", step > 23.dp)
            assertTrue("The microphone never covers the icon beside it.", step - voiceReach(step) >= 11.5f.dp)
        }
        assertEquals("With the default tools a finger has as much room as before.", 56.dp, voiceReach(toolStep(397.dp, 5)) + 22.dp)
    }
}
