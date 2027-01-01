package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.inset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em

/** A card's blue title with its symbol. */
@Composable
fun CardHeader(icon: Int, title: String, modifier: Modifier = Modifier) {
    val ios = LocalIos.current
    Row(modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        Icon(painterResource(icon), contentDescription = null, tint = ios.tint, modifier = Modifier.size(16.5.dp))
        Text(title, color = ios.tint, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
    }
}

/** Digits of one width, as Apple sets them. The font's own 1 of that width stands on a foot, so the plain one gets the room at its sides. */
fun evenDigits(number: String) = buildAnnotatedString {
    number.forEach {
        val style = when {
            it == '1' -> SpanStyle(letterSpacing = .25.em)
            it.isDigit() -> SpanStyle(fontFeatureSettings = "tnum")
            // The font raises it between digits, but does not see them when each stands in a span of its own.
            it == ':' -> SpanStyle(fontFeatureSettings = "case")
            else -> SpanStyle()
        }
        withStyle(style) { append(it) }
    }
}

/** The number a card is about, with its small gray unit. */
@Composable
fun BigNumber(value: String, unit: String? = null, modifier: Modifier = Modifier) {
    Row(modifier, Arrangement.spacedBy(5.dp)) {
        Text(evenDigits(value), style = MaterialTheme.typography.displaySmall, maxLines = 1, modifier = Modifier.alignByBaseline())
        if (unit != null) Text(unit, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Normal, color = LocalIos.current.secondary, maxLines = 1, modifier = Modifier.alignByBaseline())
    }
}

/** A word and five dots. [level] of them are filled. */
@Composable
fun Meter(title: String, level: Int) {
    val ios = LocalIos.current
    Row(Modifier.clearAndSetSemantics { contentDescription = "$title $level of 5" }, Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        Text(title, style = MaterialTheme.typography.bodySmall, color = ios.secondary, maxLines = 1)
        Canvas(Modifier.size(37.dp, 5.dp)) {
            val dot = size.height
            repeat(5) { drawCircle(if (it < level) ios.secondary else ios.track, dot / 2, Offset(dot / 2 + it * (dot + 3.dp.toPx()), dot / 2)) }
        }
    }
}

/** A ring that fills while a file arrives, with a stop square in it. Without a [part] it turns. */
@Composable
fun ProgressRing(part: Float?, color: Color = LocalIos.current.tint) {
    val filled by animateFloatAsState(part ?: .28f, label = "ring")
    val turn = if (part != null) null else rememberInfiniteTransition(label = "ring").animateFloat(0f, 360f, infiniteRepeatable(tween(1000, easing = LinearEasing)), label = "turn")
    Canvas(Modifier.size(28.dp)) {
        val line = 3.dp.toPx()
        val stop = 9.dp.toPx()
        inset(line / 2) {
            drawCircle(color.copy(alpha = .25f), style = Stroke(line))
            drawArc(color, (turn?.value ?: 0f) - 90f, 360f * filled, useCenter = false, style = Stroke(line, cap = StrokeCap.Round))
        }
        drawRoundRect(color, Offset((size.width - stop) / 2, (size.height - stop) / 2), Size(stop, stop), CornerRadius(2.dp.toPx()))
    }
}

/** The first of [texts] that fits on one line. When none does, the last one ends in an ellipsis. Long lists are full of these, so only the texts up to that one are measured. */
@Composable
fun FirstThatFits(texts: List<String>, style: TextStyle, color: Color, modifier: Modifier = Modifier) {
    val measurer = rememberTextMeasurer(texts.size)
    val shown = remember { mutableStateOf<TextLayoutResult?>(null) }
    Layout(
        // A screen reader hears the whole text, and hears it once.
        modifier.clearAndSetSemantics { text = AnnotatedString(texts.first()) }.drawBehind {
            shown.value?.let { drawText(it, color, Offset(if (layoutDirection == LayoutDirection.Rtl) size.width - it.size.width else 0f, 0f)) }
        },
    ) { _, constraints ->
        val line = texts.firstNotNullOfOrNull { text -> measurer.measure(text, style, softWrap = false, maxLines = 1).takeIf { it.size.width <= constraints.maxWidth } }
            ?: measurer.measure(texts.last(), style, TextOverflow.Ellipsis, softWrap = false, maxLines = 1, constraints = Constraints(maxWidth = constraints.maxWidth))
        shown.value = line
        layout(line.size.width.coerceAtLeast(constraints.minWidth), line.size.height.coerceAtLeast(constraints.minHeight)) { }
    }
}
