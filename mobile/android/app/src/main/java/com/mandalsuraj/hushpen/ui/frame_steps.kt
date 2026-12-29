package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.withInfiniteAnimationFrameMillis
import kotlinx.coroutines.delay

/**
 * Calls [draw] with the time of a frame, once every [step] milliseconds, for a picture that changes no more often than
 * that. Drawing on every frame takes a processor core from a model that works at the same time. The steps start at the
 * same moments everywhere, so two pictures that move share their frames.
 */
internal suspend fun everyStep(step: Long, draw: (Long) -> Unit): Nothing {
    while (true) {
        val now = withInfiniteAnimationFrameMillis { draw(it); it }
        delay(untilStep(now, step))
    }
}

/** How long after [now] the next multiple of [step] is. */
internal fun untilStep(now: Long, step: Long) = step - now.mod(step)
