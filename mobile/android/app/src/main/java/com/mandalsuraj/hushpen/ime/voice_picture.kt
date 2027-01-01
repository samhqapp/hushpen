package com.mandalsuraj.hushpen.ime

import android.animation.ValueAnimator
import androidx.compose.animation.core.withInfiniteAnimationFrameNanos
import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer

import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.pow
import kotlin.math.sin

/**
 * What moves with the voice while the microphone listens. One that lies [behind] takes the whole bar, and the others stand between the
 * cross and the check mark. [widest] is how many times as wide as tall a picture may be: wider, its bars would be blocks.
 */
enum class VoicePicture(val label: String, val behind: Boolean = false, val widest: Float = Float.MAX_VALUE) {
    Liquid("Liquid"),
    Top("From the Top", behind = true),
    Middle("Through the Middle", behind = true),
    Pulse("Thick Pulse", widest = 4.5f),
    Bars("Running Bars", widest = 10.2f),
}

/** How much of the free room a picture takes at a loud voice. */
internal const val PictureWidth = .85f
internal const val PictureHeight = .75f

/** How loud the microphone is for the pictures: the hum of a quiet room is nothing. */
internal fun heard(level: Float) = ((level - .15f) / .75f).coerceIn(0f, 1f)

/** The loudness as the pictures show it. Everything is made once, so a frame makes nothing new. */
internal class VoiceMotion {
    var time = 0f
        private set

    /** Speech shows at once and ends slowly. */
    var level = 0f
        private set

    /** The same a moment later, for the outer bars of the pulse. */
    var late = 0f
        private set

    /** How much of the newest slice of time is over, 0 to 1. */
    var part = 0f
        private set
    private val past = FloatArray(SLICES)
    private var newest = 0
    private val path = Path()

    fun advance(seconds: Float, loud: Float) {
        // After a pause the picture goes on from where it was.
        val step = seconds.coerceIn(0f, .1f)
        time += step
        level += (loud - level) * (1 - exp(-step / if (loud > level) .03f else .14f))
        late += (level - late) * (1 - exp(-step / .07f))
        part += step / SLICE
        while (part >= 1) {
            part--
            newest = (newest + 1) % SLICES
            past[newest] = 0f
        }
        past[newest] = maxOf(past[newest], level)
    }

    /** The loudness [slices] before now. */
    fun before(slices: Int) = if (slices < SLICES) past[(newest - slices).mod(SLICES)] else 0f

    /** One moment of speech that stands still, for who turned motion off. */
    fun still() {
        repeat(160) { advance(1 / 60f, madeUpVoice(20f + it / 60f)) }
        level = .6f
        late = .5f
    }

    fun DrawScope.draw(picture: VoicePicture, color: Color) = when (picture) {
        VoicePicture.Liquid -> liquid(color)
        VoicePicture.Top -> top(color)
        VoicePicture.Middle -> middle(color)
        VoicePicture.Pulse -> pulse(color)
        VoicePicture.Bars -> bars(color)
    }

    /** Three faint waves that hang down from the upper edge, so the keys stay clear. */
    private fun DrawScope.top(color: Color) {
        val loud = .14f + .86f * level
        for (layer in 0 until 3) {
            path.rewind()
            path.moveTo(0f, 0f)
            val points = points(size.width)
            for (index in 0..points) {
                val u = index / points.toFloat()
                path.lineTo(u * size.width, size.height * .8f * loud * wave(layer, u))
            }
            path.lineTo(size.width, 0f)
            path.close()
            drawPath(path, color, WaveInks[layer])
        }
    }

    /** The same waves around the middle line, with free room above and below. */
    private fun DrawScope.middle(color: Color) {
        val loud = .1f + .9f * level
        val middle = size.height / 2
        for (layer in 0 until 3) {
            path.rewind()
            val points = points(size.width)
            for (index in 0..points * 2 + 1) {
                val above = index <= points
                val u = (if (above) index else points * 2 + 1 - index) / points.toFloat()
                val reach = size.height * .4f * loud * wave(layer, u)
                val y = if (above) middle - reach else middle + reach
                if (index == 0) path.moveTo(u * size.width, y) else path.lineTo(u * size.width, y)
            }
            path.close()
            drawPath(path, color, WaveInks[layer] * 1.15f)
        }
    }

    /** How tall the [layer] of a faint wave is at [u] of the width, 0 to 1. */
    private fun wave(layer: Int, u: Float) =
        Sizes[0][layer] * (.5f + .5f * sin(u * TURN * Waves[layer] - time * WaveSpeeds[layer] * 2 + layer * 2)) * (.35f + .65f * sin(HALF * u))

    /** Three filled waves around the middle line that swell with the voice. */
    private fun DrawScope.liquid(color: Color) {
        val loud = .1f + .9f * level
        val middle = size.height / 2
        val line = 1.dp.toPx()
        for (layer in 0 until 3) {
            path.rewind()
            val points = points(size.width)
            for (index in 0..points * 2 + 1) {
                val above = index <= points
                val u = (if (above) index else points * 2 + 1 - index) / points.toFloat()
                val swing = LiquidCalm[layer] + (1 - LiquidCalm[layer]) * sin(u * TURN * LiquidWaves[layer] - time * LiquidSpeeds[layer] * 3 + layer)
                val reach = line + (middle - line) * Sizes[1][layer] * loud * sin(HALF * u).coerceAtLeast(0f).pow(1.6f) * swing
                val y = if (above) middle - reach else middle + reach
                if (index == 0) path.moveTo(u * size.width, y) else path.lineTo(u * size.width, y)
            }
            path.close()
            drawPath(path, color, LiquidInks[layer])
        }
    }

    /** Nine thick bars that jump with the voice, the middle ones most. */
    private fun DrawScope.pulse(color: Color) {
        val unit = minOf(size.width, size.height * VoicePicture.Pulse.widest) / (PULSES * 11 - 5)
        val wide = 6 * unit
        val first = (size.width - (PULSES * 11 - 5) * unit) / 2
        for (index in 0 until PULSES) {
            val out = abs(index - PULSES / 2) / (PULSES / 2f)
            val loud = (if (out < .5f) level else late) * (1 - out * .62f) * (.72f + .28f * sin(time * 9 + index * 1.9f))
            bar(color, first + index * 11 * unit, wide, loud, 1 - out * .35f)
        }
    }

    /** Every bar is a moment of the voice, and all of them run to the left. */
    private fun DrawScope.bars(color: Color) {
        // The same number of bars in any room, but fewer beside the words, where so many would be hairlines.
        val span = minOf(size.width, size.height * VoicePicture.Bars.widest)
        val count = (span / (size.height * .14f)).toInt().coerceIn(1, RUNNING)
        val pitch = span / count
        val wide = pitch * .55f
        val left = (size.width - span) / 2
        for (back in 0..count + 1) {
            val x = span - (back + part) * pitch
            // They fade at both ends, and the newest one grows in.
            val seen = smooth((x + wide) / (pitch * 5)) * smooth((span - x) / (pitch * 2))
            bar(color, left + x, wide, before(back) * seen, seen)
        }
    }

    private fun DrawScope.bar(color: Color, left: Float, wide: Float, loud: Float, ink: Float) {
        val x = left + wide / 2
        // The round ends make a silent bar a dot.
        val half = (size.height - wide) / 2 * loud
        drawLine(color, Offset(x, size.height / 2 - half), Offset(x, size.height / 2 + half + .01f), wide, StrokeCap.Round, alpha = ink)
    }

    private fun DrawScope.points(width: Float) = (width / 6.dp.toPx()).toInt().coerceIn(40, 200)

    private companion object {
        /** One bar stands for this long. */
        const val SLICE = .055f
        const val SLICES = 64
        const val PULSES = 9
        const val RUNNING = 30
        const val TURN = (2 * PI).toFloat()
        const val HALF = PI.toFloat()
        val Sizes = arrayOf(floatArrayOf(1f, .74f, .46f), floatArrayOf(1f, .78f, .5f))
        val WaveInks = floatArrayOf(.1f, .13f, .2f)
        val Waves = floatArrayOf(1.1f, 1.7f, 2.3f)
        val WaveSpeeds = floatArrayOf(1f, -1.3f, 1.8f)
        val LiquidInks = floatArrayOf(.28f, .34f, .95f)
        val LiquidWaves = floatArrayOf(1.5f, 2.1f, 2.6f)
        val LiquidSpeeds = floatArrayOf(1f, -1.4f, 1.9f)

        /** The faint ones stay tall, so the picture fills its room, and the strong one has deep valleys. */
        val LiquidCalm = floatArrayOf(.7f, .7f, .55f)
    }
}

private fun smooth(value: Float): Float {
    val x = value.coerceIn(0f, 1f)
    return x * x * (3 - 2 * x)
}

/** A voice for the previews: words with short gaps, and a breath every few seconds. */
internal fun madeUpVoice(time: Float): Float {
    val word = smooth((sin(time * .95f) + .72f) * 1.9f)
    val syllable = .18f + .82f * abs(sin(time * 4.3f + sin(time * 1.7f) * 1.4f)).pow(1.3f)
    return word * syllable * (.7f + .3f * sin(time * .6f + 1))
}

/**
 * Draws [picture] for the loudness that [loud] tells, 0 to 1, at a time in seconds. Each frame draws this one canvas again and
 * nothing around it. It rests while it is not [moving] or the keyboard is closed, and stands still when Android's animations are off.
 */
@Composable
internal fun VoiceCanvas(picture: VoicePicture, color: Color, modifier: Modifier = Modifier, moving: Boolean = true, loud: (Float) -> Float) {
    val moves = remember { ValueAnimator.areAnimatorsEnabled() }
    val motion = remember { VoiceMotion().apply { if (!moves) still() } }
    val level by rememberUpdatedState(loud)
    val frame = remember { mutableLongStateOf(0L) }
    if (moves && moving) LaunchedEffect(motion) {
        var last = 0L
        val onFrame = { now: Long ->
            val step = if (last == 0L) 0f else (now - last) / 1e9f
            last = now
            motion.advance(step, level(motion.time))
            frame.longValue = now
        }
        while (true) withInfiniteAnimationFrameNanos(onFrame)
    }
    Spacer(modifier.graphicsLayer().drawBehind {
        frame.longValue
        with(motion) { draw(picture, color) }
    })
}
