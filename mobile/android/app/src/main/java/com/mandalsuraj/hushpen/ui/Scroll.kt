package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.AnimationVector2D
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.TwoWayConverter
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animateTo
import androidx.compose.animation.core.exponentialDecay
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.OverscrollEffect
import androidx.compose.foundation.OverscrollFactory
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.PointerInputModifierNode
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.sign

/**
 * Fades 20 dp at each side that has more to scroll to. Under a bar, [start] and [end] stay hidden first. A list that is [reversed] begins at its end.
 * Over one even color, [ground] is that color: an upright list then only gets a strip of it at each end, which looks the same and costs far less.
 */
@Composable
fun Modifier.edgeFade(scroll: ScrollableState, vertical: Boolean = true, start: () -> Dp = { 0.dp }, end: Dp = 0.dp, reversed: Boolean = false, ground: Color? = null): Modifier {
    val before = if (reversed) scroll.canScrollForward else scroll.canScrollBackward
    val after = if (reversed) scroll.canScrollBackward else scroll.canScrollForward
    val lead by animateFloatAsState(if (before) 0f else 1f, FadeIn, label = "lead")
    val trail by animateFloatAsState(if (after) 0f else 1f, FadeIn, label = "trail")
    if (ground != null && vertical) return drawWithCache {
        val half = size.height / 2
        /** The strip at one end: the ground over what stays [hidden], then less and less of it. */
        fun strip(hidden: Float): Pair<Float, Brush>? {
            val tall = (hidden + EdgeDepth.toPx()).coerceAtMost(maxOf(half, hidden))
            if (tall <= 0f) return null
            return tall to Brush.verticalGradient(0f to ground, hidden / tall to ground, 1f to ground.copy(alpha = 0f), startY = 0f, endY = tall)
        }
        val first = strip(start().toPx())
        val last = strip(end.toPx())
        onDrawWithContent {
            drawContent()
            if (first != null && lead < 1f) drawRect(first.second, size = Size(size.width, first.first), alpha = 1f - lead)
            if (last != null && trail < 1f) scale(1f, -1f) { drawRect(last.second, size = Size(size.width, last.first), alpha = 1f - trail) }
        }
    }
    // A fade over anything else needs a picture of its own to cut from. That costs memory and time, so only while an edge fades.
    return graphicsLayer { compositingStrategy = if (lead == 1f && trail == 1f) CompositingStrategy.Auto else CompositingStrategy.Offscreen }.drawWithCache {
        if (lead == 1f && trail == 1f) return@drawWithCache onDrawWithContent { drawContent() }
        val long = if (vertical) size.height else size.width
        fun at(dp: Dp) = (dp.toPx() / long).coerceIn(0f, 1f)
        val from = Color.Black.copy(alpha = lead)
        val to = Color.Black.copy(alpha = trail)
        val stops = arrayOf(
            0f to from,
            at(start()) to from,
            at(start() + EdgeDepth).coerceAtMost(.5f) to Color.Black,
            (1f - at(end + EdgeDepth)).coerceAtLeast(.5f) to Color.Black,
            1f - at(end) to to,
            1f to to,
        )
        val fade = if (vertical) Brush.verticalGradient(*stops) else Brush.horizontalGradient(*stops)
        onDrawWithContent {
            drawContent()
            drawRect(fade, blendMode = BlendMode.DstIn)
        }
    }
}

internal val EdgeDepth = 20.dp
private val FadeIn = tween<Float>(180, easing = LinearOutSlowInEasing)

/** Apple's rubber band: past its end the page follows the finger less and less, and springs back when it lifts. */
object RubberBand : OverscrollFactory {
    override fun createOverscrollEffect(): OverscrollEffect = BandEffect()
    override fun equals(other: Any?) = other === this
    override fun hashCode() = 1
}

internal class BandEffect : OverscrollEffect {
    /** How far the finger went past the end. */
    private var pull by mutableStateOf(Offset.Zero)
    private var area = IntSize.Zero
    private var touched = false

    /** How far the page is below its place. What lies over the page and belongs to it follows. */
    val down get() = band(pull.y, area.height)

    override val isInProgress get() = pull != Offset.Zero

    override fun applyToScroll(delta: Offset, source: NestedScrollSource, performScroll: (Offset) -> Offset): Offset {
        // A finger that comes back takes up the stretch before the page scrolls.
        val back = Offset(undo(pull.x, delta.x), undo(pull.y, delta.y))
        pull += back
        val left = delta - back
        val scrolled = performScroll(left)
        val past = left - scrolled
        if (!touched || source != NestedScrollSource.UserInput || past.getDistance() < .5f) return back + scrolled
        pull += past
        return delta
    }

    private fun undo(pull: Float, delta: Float) = if (pull == 0f || delta == 0f || sign(pull) == sign(delta)) 0f else if (abs(delta) > abs(pull)) -pull else delta

    override suspend fun applyToFling(velocity: Velocity, performFling: suspend (Velocity) -> Velocity) {
        val left = if (isInProgress) velocity else velocity - performFling(velocity)
        val from = Offset(band(pull.x, area.width), band(pull.y, area.height))
        if (from == Offset.Zero && left == Velocity.Zero) return
        AnimationState(OffsetVector, from, Offset(left.x, left.y)).animateTo(Offset.Zero, spring(dampingRatio = 1f, stiffness = 120f, visibilityThreshold = Offset(.5f, .5f))) {
            pull = Offset(unband(value.x, area.width), unband(value.y, area.height))
        }
        pull = Offset.Zero
    }

    /** Apple's curve: 0.55 of the finger at first, and never a whole page. */
    private fun band(pull: Float, room: Int) = if (room == 0) 0f else (1f - 1f / (abs(pull) * .55f / room + 1f)) * room * sign(pull)
    private fun unband(shift: Float, room: Int) = if (room == 0) 0f else (1f / (1f - (abs(shift) / room).coerceAtMost(.95f)) - 1f) * room / .55f * sign(shift)

    override val node: DelegatableNode = object : Modifier.Node(), LayoutModifierNode, PointerInputModifierNode {
        override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
            val content = measurable.measure(constraints)
            area = IntSize(content.width, content.height)
            return layout(content.width, content.height) {
                content.placeWithLayer(0, 0) {
                    translationX = band(pull.x, area.width)
                    translationY = band(pull.y, area.height)
                }
            }
        }

        // A mouse wheel never lifts, so it would leave the page stretched.
        override fun onPointerEvent(pointerEvent: PointerEvent, pass: PointerEventPass, bounds: IntSize) {
            if (pass == PointerEventPass.Initial) touched = pointerEvent.changes.any { it.pressed && it.type != PointerType.Mouse }
        }

        override fun onCancelPointerInput() {
            touched = false
        }
    }

    private companion object {
        val OffsetVector = TwoWayConverter<Offset, AnimationVector2D>({ AnimationVector2D(it.x, it.y) }, { Offset(it.v1, it.v2) })
    }
}

/**
 * Apple's fling: the list keeps 0.998 of its speed each millisecond and stands still below 10 points a second (measured in the Settings app of iOS 27).
 * Compose goes on to a tenth of a pixel a second, and a tap on a list that still moves only stops it.
 */
@Composable
fun appleFling(): FlingBehavior {
    val end = with(LocalDensity.current) { 10.dp.toPx() }
    return remember(end) { AppleFling(end) }
}

private class AppleFling(private val end: Float) : FlingBehavior {
    private val decay = exponentialDecay<Float>(frictionMultiplier = .4767f, absVelocityThreshold = end)

    /** Only a list that hits its end has speed left, for the rubber band. */
    override suspend fun ScrollScope.performFling(initialVelocity: Float): Float {
        if (abs(initialVelocity) <= end) return 0f
        var left = 0f
        var last = 0f
        AnimationState(0f, initialVelocity).animateDecay(decay) {
            val step = value - last
            val moved = scrollBy(step)
            last = value
            if (abs(step - moved) > .5f) {
                left = velocity
                cancelAnimation()
            }
        }
        return left
    }
}
