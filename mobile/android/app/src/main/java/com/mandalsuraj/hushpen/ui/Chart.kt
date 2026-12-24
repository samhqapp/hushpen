package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import kotlin.math.floor
import kotlin.math.log10
import kotlin.math.pow

/** One bar: [label] stands under it when it is not empty, and [name] is what the callout calls it. */
class ChartBar(val value: Int, val label: String, val name: String)

/** Round numbers from 0 to at least [peak], in two to four steps: 0, 50, 100, 150. */
internal fun axisSteps(peak: Int): List<Int> {
    val rough = peak.coerceAtLeast(4) / 4.0
    val size = 10.0.pow(floor(log10(rough)))
    val step = (listOf(1, 2, 5, 10).first { it * size >= rough } * size).toInt()
    return (0..(peak.coerceAtLeast(1) + step - 1) / step).map { it * step }
}

/**
 * Bars like in Apple's Health app. The [chosen] bar is full blue and carries a small card with its number.
 * A tap or a sideways drag chooses another bar.
 */
@Composable
fun BarChart(bars: List<ChartBar>, current: Int, chosen: Int, unit: (Int) -> String, spoken: String, onChoose: (Int) -> Unit, modifier: Modifier = Modifier) {
    val ios = LocalIos.current
    val haptics = LocalHapticFeedback.current
    val measurer = rememberTextMeasurer()
    val small = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.Normal)
    val number = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold)
    val steps = remember(bars) { axisSteps(bars.maxOf { it.value }) }
    val grown = remember(bars) { Animatable(0f) }
    LaunchedEffect(grown) { grown.animateTo(1f, spring(dampingRatio = .9f, stiffness = 260f)) }
    val pick by rememberUpdatedState { index: Int ->
        if (index != chosen) {
            haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
            onChoose(index)
        }
    }
    Canvas(
        modifier
            .fillMaxWidth()
            .height(236.dp)
            .semantics { contentDescription = "$spoken: ${bars.filter { it.value > 0 }.joinToString { "${it.name} ${it.value}" }.ifEmpty { "nothing yet" }}" }
            .pointerInput(bars.size) {
                fun at(x: Float) = (x / ((size.width - AxisWidth.toPx()) / bars.size)).toInt().coerceIn(bars.indices)
                detectTapGestures { pick(at(it.x)) }
            }
            .pointerInput(bars.size) {
                fun at(x: Float) = (x / ((size.width - AxisWidth.toPx()) / bars.size)).toInt().coerceIn(bars.indices)
                detectHorizontalDragGestures { change, _ ->
                    change.consume()
                    pick(at(change.position.x))
                }
            },
    ) {
        val top = 48.dp.toPx()
        val bottom = size.height - 20.dp.toPx()
        val right = size.width - AxisWidth.toPx()
        val pitch = right / bars.size
        fun height(value: Int) = (bottom - top) * value / steps.last()

        steps.forEach { step ->
            val y = bottom - height(step)
            drawLine(ios.separator, Offset(0f, y), Offset(right, y), 1.dp.toPx())
            val text = measurer.measure("%,d".format(step), small)
            drawText(text, ios.secondary, Offset(right + 6.dp.toPx(), y - text.size.height / 2f))
        }
        val pale = ios.tint.copy(alpha = .35f).compositeOver(ios.item) // solid, so the lines behind do not shine through
        val center = pitch * (chosen + .5f)
        drawLine(ios.off, Offset(center, top - 6.dp.toPx()), Offset(center, bottom), 1.dp.toPx())
        bars.forEachIndexed { index, bar ->
            val wide = pitch * .62f
            val left = pitch * index + (pitch - wide) / 2
            val tall = height(bar.value) * grown.value
            if (tall > 0f) {
                val round = CornerRadius(minOf(6.dp.toPx(), wide / 2, tall))
                drawPath(Path().apply { addRoundRect(RoundRect(left, bottom - tall, left + wide, bottom, topLeftCornerRadius = round, topRightCornerRadius = round)) }, if (index == chosen) ios.tint else pale)
            }
            if (bar.label.isNotEmpty()) {
                val text = measurer.measure(bar.label, if (index == current) small.copy(fontWeight = FontWeight.SemiBold) else small)
                drawText(text, if (index == current) ios.label else ios.secondary, Offset((left + wide / 2 - text.size.width / 2f).coerceIn(0f, right - text.size.width), bottom + 5.dp.toPx()))
            }
        }

        // The small card over the chosen bar.
        val name = measurer.measure(bars[chosen].name, small)
        val value = measurer.measure(unit(bars[chosen].value), number)
        val wide = maxOf(name.size.width, value.size.width) + 20.dp.toPx()
        val tall = name.size.height + value.size.height + 8.dp.toPx()
        val x = (center - wide / 2).coerceIn(0f, size.width - wide)
        drawRoundRect(ios.fill, Offset(x, 0f), Size(wide, tall), CornerRadius(10.dp.toPx()))
        drawText(name, ios.secondary, Offset(x + 10.dp.toPx(), 4.dp.toPx()))
        drawText(value, ios.label, Offset(x + 10.dp.toPx(), 4.dp.toPx() + name.size.height))
    }
}

/** The room for the numbers at the right. */
private val AxisWidth = 40.dp
