package com.mandalsuraj.hushpen.ime

import kotlin.math.abs

/** Positions are in dp from touch-down, including the lift event of a quick flick. */
internal class SpaceTrackpad(start: Long) {
    private val deadline = start + 135L
    private var last = start
    private var x = 0f
    private var y = 0f
    private var fraction = 0f
    var active = false
        private set
    var vertical = false
        private set
    val remaining get() = deadline - last

    fun hold() {
        active = true
        last = deadline
    }

    fun move(toX: Float, toY: Float, time: Long): Int {
        val elapsed = (time - last).coerceAtLeast(1)
        last = time
        if (!active && time < deadline && abs(toX) < 7f && abs(toY) < 7f) return 0
        val first = !active
        active = true
        val dx = toX - x
        val dy = toY - y
        x = toX
        y = toY
        if (dx == 0f && dy == 0f) return 0
        val line = abs(dy) > abs(dx) * 1.4f
        val distance = if (line) dy else dx
        val reverse = distance * fraction < 0f
        if (line != vertical || reverse) fraction = 0f
        vertical = line
        if (line) {
            fraction += distance / 24f
        } else {
            // Smoothly raise the gain from 1x to 3x between 200 and 1200 dp/s.
            val speed = (abs(dx) / elapsed - .2f).coerceIn(0f, 1f)
            val extra = 2f * speed * speed * (3f - 2f * speed)
            val steps = dx / 7f
            val accelerated = if (first || reverse) steps - steps.coerceIn(-1f, 1f) else steps
            fraction += steps + accelerated * extra
        }
        val whole = fraction.toInt()
        fraction -= whole
        return whole
    }
}
