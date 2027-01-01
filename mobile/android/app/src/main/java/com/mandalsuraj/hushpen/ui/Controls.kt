package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import kotlin.math.roundToInt

/** Apple's switch: a 63 x 28 track and a wide 37 x 24 knob with 2 around it. The row it sits in takes the tap. */
@Composable
fun IosSwitch(on: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val colors = LocalIos.current
    val at by animateFloatAsState(if (on) 1f else 0f, spring(dampingRatio = .9f, stiffness = 600f), label = "switch")
    Canvas(modifier.size(63.dp, 28.dp).alpha(if (enabled) 1f else .4f)) {
        val gap = 2.dp.toPx()
        val knob = Size(37.dp.toPx(), size.height - gap * 2)
        val travel = size.width - knob.width - gap * 2
        val shift = if (layoutDirection == LayoutDirection.Rtl) 1f - at else at
        drawRoundRect(lerp(colors.off, colors.green, at.coerceIn(0f, 1f)), cornerRadius = CornerRadius(size.height / 2))
        drawRoundRect(Color.White, Offset(gap + travel * shift, gap), knob, CornerRadius(knob.height / 2))
    }
}

/** Apple's minus and plus capsule. [value] is read out; the row shows it. */
@Composable
fun IosStepper(label: String, value: String, canLess: Boolean, canMore: Boolean, onStep: (Int) -> Unit, modifier: Modifier = Modifier) {
    val colors = LocalIos.current
    Row(
        modifier
            .size(93.dp, 32.dp)
            .clip(CircleShape)
            .background(colors.fill)
            .drawBehind {
                val tall = 24.dp.toPx()
                drawRect(colors.tertiary, Offset((size.width - 1.dp.toPx()) / 2, (size.height - tall) / 2), Size(1.dp.toPx(), tall))
            },
    ) {
        listOf(-1 to canLess, 1 to canMore).forEach { (by, enabled) ->
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clearAndSetSemantics {
                        contentDescription = "$label, ${if (by < 0) "less" else "more"}"
                        stateDescription = value
                        role = Role.Button
                        if (enabled) onClick { onStep(by); true } else disabled()
                    }
                    .clickable(enabled = enabled) { onStep(by) },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    painterResource(if (by < 0) R.drawable.f7_minus else R.drawable.f7_plus),
                    contentDescription = null, tint = colors.label, modifier = Modifier.size(20.dp).alpha(if (enabled) 1f else .25f),
                )
            }
        }
    }
}

/** Apple's segments: a gray capsule whose chosen part slides to the tapped one. */
@Composable
fun <T> IosSegments(options: List<Pair<T, String>>, chosen: T, onPick: (T) -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val colors = LocalIos.current
    val at by animateFloatAsState(options.indexOfFirst { it.first == chosen }.coerceAtLeast(0).toFloat(), spring(dampingRatio = .9f, stiffness = 600f), label = "segment")
    Row(
        modifier
            .fillMaxWidth()
            .height(32.dp)
            .clip(CircleShape)
            .background(colors.segments)
            .drawBehind {
                val gap = 2.dp.toPx()
                val part = (size.width - gap * 2) / options.size
                val shift = if (layoutDirection == LayoutDirection.Rtl) options.size - 1 - at else at
                drawRoundRect(colors.chosen, Offset(gap + part * shift, gap), Size(part, size.height - gap * 2), CornerRadius(size.height / 2))
            },
    ) {
        options.forEach { (value, title) ->
            val on = value == chosen
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clearAndSetSemantics {
                        contentDescription = title
                        role = Role.Tab
                        selected = on
                        if (enabled) onClick { onPick(value); true } else disabled()
                    }
                    .clip(CircleShape)
                    .clickable(interactionSource = null, indication = FocusFill, enabled = enabled) { onPick(value) },
                contentAlignment = Alignment.Center,
            ) {
                Text(title, color = colors.label, fontSize = 13.sp, fontWeight = if (on) ChosenWeight else SegmentWeight, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 4.dp))
            }
        }
    }
}

/** Apple's slider over fixed [steps]: a 6 pt line and a wide knob that follows the finger from the first touch, or the arrow keys. */
@Composable
fun IosSlider(label: String, steps: List<Int>, value: Int, onValue: (Int) -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, spoken: (Int) -> String = { "$it" }) {
    val colors = LocalIos.current
    val tint = controlTint()
    val index = steps.indexOf(value).coerceAtLeast(0)
    val last = steps.lastIndex.coerceAtLeast(1)
    val change by rememberUpdatedState(onValue)
    val flipped = LocalLayoutDirection.current == LayoutDirection.Rtl
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    Canvas(
        modifier
            .fillMaxWidth()
            .height(32.dp)
            .alpha(if (enabled) 1f else .4f)
            .clearAndSetSemantics {
                contentDescription = label
                stateDescription = spoken(value)
                progressBarRangeInfo = ProgressBarRangeInfo(index.toFloat(), 0f..last.toFloat(), last - 1)
                if (enabled) setProgress { target -> change(steps[target.roundToInt().coerceIn(steps.indices)]); true } else disabled()
            }
            .onKeyEvent {
                val by = when (it.key) {
                    Key.DirectionRight -> if (flipped) -1 else 1
                    Key.DirectionLeft -> if (flipped) 1 else -1
                    else -> return@onKeyEvent false
                }
                if (it.type == KeyEventType.KeyDown) change(steps[(index + by).coerceIn(steps.indices)])
                true
            }
            .focusable(enabled, source)
            .pointerInput(steps, enabled, flipped) {
                if (!enabled) return@pointerInput
                awaitEachGesture {
                    val knob = 37.dp.toPx()
                    fun pick(x: Float) {
                        val part = ((x - knob / 2) / (size.width - knob)).coerceIn(0f, 1f)
                        change(steps[((if (flipped) 1 - part else part) * last).roundToInt()])
                    }
                    val down = awaitFirstDown()
                    pick(down.position.x)
                    horizontalDrag(down.id) {
                        it.consume()
                        pick(it.position.x)
                    }
                }
            },
    ) {
        val knob = Size(37.dp.toPx(), 24.dp.toPx())
        val line = 6.dp.toPx()
        val part = index / last.toFloat()
        val left = (size.width - knob.width) * if (flipped) 1 - part else part
        val top = (size.height - line) / 2
        val round = CornerRadius(line / 2)
        if (focused) drawRoundRect(colors.pressed, cornerRadius = CornerRadius(size.height / 2))
        drawRoundRect(colors.track, Offset(0f, top), Size(size.width, line), round)
        if (flipped) drawRoundRect(tint, Offset(left, top), Size(size.width - left, line), round)
        else drawRoundRect(tint, Offset(0f, top), Size(left + knob.width / 2, line), round)
        val knobTop = (size.height - knob.height) / 2
        // A soft edge, so the white knob shows on a white row.
        for (ring in 3 downTo 1) {
            val out = ring * 1.dp.toPx()
            drawRoundRect(Color.Black.copy(alpha = .035f), Offset(left - out, knobTop - out), Size(knob.width + out * 2, knob.height + out * 2), CornerRadius(knob.height))
        }
        drawRoundRect(Color.White, Offset(left, knobTop), knob, CornerRadius(knob.height / 2))
    }
}

/** How long each of the eight pictures of the spinner stays. */
private const val SPOKE_MS = 100L

/** Apple's eight turning spokes. */
@Composable
fun IosSpinner(color: Color, modifier: Modifier = Modifier.size(20.dp)) {
    var lead by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) { everyStep(SPOKE_MS) { lead = (it / SPOKE_MS).mod(8) } }
    Canvas(modifier.semantics { contentDescription = "In progress" }) {
        val reach = size.minDimension / 2
        repeat(8) { spoke ->
            val age = (lead - spoke).mod(8)
            rotate(45f * spoke) {
                drawLine(color, Offset(center.x, center.y - reach * .95f), Offset(center.x, center.y - reach * .5f), reach * .2f, StrokeCap.Round, alpha = 1f - age * .11f)
            }
        }
    }
}

/** The hairline between two rows of a group. It takes no room of its own: it lies on the lower edge of the row above, as Apple's does. */
@Composable
fun RowLine(start: Dp = LocalPageFrame.current.inset, end: Dp = LocalPageFrame.current.inset) {
    val color = LocalIos.current.separator
    Box(Modifier.fillMaxWidth().drawBehind {
        val from = if (layoutDirection == LayoutDirection.Rtl) end else start
        val to = if (layoutDirection == LayoutDirection.Rtl) start else end
        val wide = 1.dp.toPx()
        drawRect(color, Offset(from.toPx(), -wide), Size(size.width - (from + to).toPx(), wide))
    })
}

/** The finest line there is, between two parts of one card. It fades out at both ends. */
@Composable
fun FadedLine() {
    val color = LocalIos.current.separator
    Box(Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(with(LocalDensity.current) { 1.toDp() }).background(Brush.horizontalGradient(0f to Color.Transparent, .06f to color, .94f to color, 1f to Color.Transparent)))
}

/** The arrow of a row that opens a page. Its ink ends where a value without an arrow would. A [turn] of 90 points it down. */
@Composable
fun Chevron(turn: Float = 0f) {
    Icon(painterResource(R.drawable.f7_chevron_right_bold), contentDescription = null, tint = LocalIos.current.off, modifier = Modifier.offset(x = 1.6.dp).size(15.dp).mirrored().rotate(turn))
}

/** Turns an arrow around in languages that read from the right. */
@Composable
fun Modifier.mirrored(): Modifier = if (LocalLayoutDirection.current == LayoutDirection.Rtl) scale(-1f, 1f) else this
