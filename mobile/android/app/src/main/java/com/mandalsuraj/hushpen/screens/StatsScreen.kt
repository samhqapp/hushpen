package com.mandalsuraj.hushpen.screens

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.inset
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.StatsRange
import com.mandalsuraj.hushpen.data.StatsSummary
import com.mandalsuraj.hushpen.data.Streak
import com.mandalsuraj.hushpen.data.Trend
import com.mandalsuraj.hushpen.data.durationParts
import com.mandalsuraj.hushpen.data.trends
import com.mandalsuraj.hushpen.data.wordCount
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardHeader
import com.mandalsuraj.hushpen.ui.CardSide
import com.mandalsuraj.hushpen.ui.GroupGap
import com.mandalsuraj.hushpen.ui.IosSegments
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalRoom
import com.mandalsuraj.hushpen.ui.Room
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.time.temporal.WeekFields
import java.util.Locale

/** Three rings against the person's own usual period, this month as a calendar of small rings, and the trends. All of it is counted from this phone's own history. */
@Composable
fun StatsScreen(home: HomeViewModel, typingSpeed: Int) {
    val activity by home.activity.collectAsStateWithLifecycle()
    var range by rememberSaveable { mutableStateOf(StatsRange.Week) }
    ListScreen("Stats") {
        Column(Modifier.padding(start = CardSide, end = CardSide, bottom = GroupGap).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
            IosSegments(StatsRange.entries.map { it to it.title }, range, { range = it }, Modifier.widthIn(max = 480.dp).fillMaxWidth())
            activity?.let { all ->
                val today = LocalDate.now()
                val summary = remember(all, range, typingSpeed, today) { StatsSummary(all, range, typingSpeed = typingSpeed) }
                if (LocalRoom.current == Room.Phone) {
                    Rings(summary, Modifier)
                    MonthOfRings(all, today, Modifier)
                } else {
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Max), Arrangement.spacedBy(12.dp)) {
                        Rings(summary, Modifier.weight(1f).fillMaxHeight())
                        MonthOfRings(all, today, Modifier.weight(1f).fillMaxHeight())
                    }
                }
                Trends(remember(all, today) { trends(all) })
            }
        }
    }
}

/** A full ring stands for [goal]. Without one, in a first period, anything fills it. */
internal class Ring(val name: String, val color: Color, val value: String, val goal: String, part: Double) {
    val part = part.toFloat()
}

private fun part(value: Double, goal: Double?) = if (goal != null && goal > 0) value / goal else if (value > 0) 1.0 else 0.0

/** The words, the saved time and the days of a period, for Stats and for Home. */
@Composable
internal fun ringsOf(summary: StatsSummary): List<Ring> {
    val ios = LocalIos.current
    val usual = summary.usual
    val (saved, unit) = durationParts(summary.savedSeconds)
    val savedGoal = usual?.let { durationParts(it.savedSeconds) }
    return listOf(
        Ring("Words", ios.tint, "%,d".format(summary.words), usual?.let { "of ${short(it.words)}" }.orEmpty(), part(summary.words.toDouble(), usual?.words?.toDouble())),
        Ring(
            "Time saved", ios.green, saved,
            if (savedGoal == null) unit else if (savedGoal.second == unit) "of ${savedGoal.first} $unit" else "$unit of ${savedGoal.first} ${savedGoal.second}",
            part(summary.savedSeconds, usual?.savedSeconds),
        ),
        if (summary.range == StatsRange.Day) Ring("Dictations", ios.orange, "${summary.sessions}", usual?.let { "of ${it.sessions}" }.orEmpty(), part(summary.sessions.toDouble(), usual?.sessions?.toDouble()))
        else Ring("Days", ios.orange, "${summary.activeDays}", "of ${summary.days.size}", summary.activeDays.toDouble() / summary.days.size),
    )
}

@Composable
private fun Rings(summary: StatsSummary, modifier: Modifier) = Card(modifier) {
    val rings = ringsOf(summary)
    val usual = summary.usual
    // Large text needs the whole width.
    if (LocalDensity.current.fontScale > 1.3f) {
        RingStack(rings, Modifier.align(Alignment.CenterHorizontally))
        Legend(rings, Modifier.padding(top = 16.dp))
    } else {
        val wide = if (LocalRoom.current == Room.Phone) .48f else .55f
        // Beside the calendar the card is taller than the rings, which stay in its middle.
        Spacer(Modifier.weight(1f))
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(22.dp), Alignment.CenterVertically) {
            RingStack(rings, Modifier.weight(wide, fill = false))
            Legend(rings, Modifier.weight(1f - wide))
        }
        Spacer(Modifier.weight(1f))
    }
    val period = summary.range.title.lowercase()
    val explained = when {
        usual != null -> "A ring is full when you reach your average $period."
        summary.sessions == 0 -> "No dictations in this period yet."
        summary.range == StatsRange.Day -> "From tomorrow, each ring compares the day with today."
        else -> "From next $period, each ring compares it with this $period."
    }
    Text(explained, style = MaterialTheme.typography.bodySmall, color = LocalIos.current.secondary,modifier = Modifier.padding(top = 12.dp))
}

/** Bold digits of this size stand closer in this font than Apple's do, a 2 and a 4 even touch. */
private val DigitGap = .012.em

/** A usual number is an average, so its thousands say enough. */
private fun short(goal: Int) = if (goal < 10_000) "%,d".format(goal) else "%,dK".format((goal + 500) / 1000)

@Composable
internal fun Legend(rings: List<Ring>, modifier: Modifier) = Column(modifier, Arrangement.spacedBy(10.dp)) {
    rings.forEach { LegendMark(it, Modifier) }
}

/** The same side by side, for a card as wide as an upright tablet. */
@Composable
internal fun LegendRow(rings: List<Ring>, modifier: Modifier) = Row(modifier, Arrangement.spacedBy(12.dp)) {
    rings.forEach { LegendMark(it, Modifier.weight(1f)) }
}

@Composable
private fun LegendMark(ring: Ring, modifier: Modifier) = Column(modifier.semantics(mergeDescendants = true) { }) {
    Text(ring.name, style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold), color = ring.color, maxLines = 1)
    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Text(ring.value, style = MaterialTheme.typography.titleLarge, letterSpacing = DigitGap, maxLines = 1, modifier = Modifier.alignByBaseline())
        Text(ring.goal, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.alignByBaseline())
    }
}

/** The rings one in another. They fill up when they come, or are there at once when they stand [still]. */
@Composable
internal fun RingStack(rings: List<Ring>, modifier: Modifier, still: Boolean = false) {
    var drawn by remember { mutableStateOf(still) }
    LaunchedEffect(Unit) { drawn = true }
    val parts = rings.map { animateFloatAsState(if (drawn) it.part.coerceAtMost(2f) else 0f, tween(600, easing = FastOutSlowInEasing), label = it.name) }
    // With a largest height too, or the cards of a wide tablet get as tall as rings of their full width.
    Canvas(modifier.sizeIn(maxWidth = 184.dp, maxHeight = 184.dp).aspectRatio(1f)) {
        val line = size.minDimension * .112f
        val gap = minOf(3.dp.toPx(), size.minDimension * .04f)
        rings.forEachIndexed { index, ring -> inset(index * (line + gap)) { drawRing(ring.color, parts[index].value, line) } }
    }
}

/** A ring that is full at 1. What goes past it lies over it in a lighter color. */
private fun DrawScope.drawRing(color: Color, part: Float, line: Float) = inset(line / 2) {
    val stroke = Stroke(line, cap = StrokeCap.Round)
    drawCircle(color.copy(alpha = .18f), style = stroke)
    if (part > 0f) drawArc(color, -90f, 360f * part.coerceAtMost(1f), useCenter = false, style = stroke)
    if (part > 1f) drawArc(lerp(color, Color.White, .3f), -90f, 360f * (part - 1f).coerceAtMost(1f), useCenter = false, style = stroke)
}

/** This month as a calendar. A day's ring is full at the words of a usual day. */
@Composable
private fun MonthOfRings(all: List<Activity>, today: LocalDate, modifier: Modifier) = Card(modifier) {
    val ios = LocalIos.current
    val month = remember(all, today) { StatsSummary(all, StatsRange.Month) }
    val usual = remember(all, today) { StatsSummary(all, StatsRange.Day).usual?.words }
    val streak = remember(all, today) { Streak(all).days }
    val before = month.start.get(WeekFields.of(Locale.getDefault()).dayOfWeek()) - 1
    val small = MaterialTheme.typography.labelSmall
    CardHeader(R.drawable.f7_flame, month.start.format(DateTimeFormatter.ofPattern("LLLL")))
    UnderHeader(if (streak == 0) "No days in a row yet" else if (streak == 1) "1 day in a row" else "$streak days in a row")
    Column(Modifier.fillMaxWidth().padding(top = 10.dp), Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().clearAndSetSemantics { }) {
            repeat(7) { place ->
                val name = month.start.plusDays((place - before).toLong()).dayOfWeek.getDisplayName(TextStyle.NARROW, Locale.getDefault())
                Text(name, style = small, color = ios.secondary, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
            }
        }
        (0 until before + month.days.size).chunked(7).forEach { week ->
            Row(Modifier.fillMaxWidth()) {
                repeat(7) { place ->
                    val index = week.first() + place - before
                    Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                        if (index in month.days.indices) DayRing(month.start.plusDays(index.toLong()), today, month.days[index], usual)
                    }
                }
            }
        }
    }
}

@Composable
private fun DayRing(day: LocalDate, today: LocalDate, words: Int, usual: Int?) {
    val ios = LocalIos.current
    val spoken = "${shortDateLabel(LocalContext.current, day)}, ${wordCount(words)}"
    val part = part(words.toDouble(), usual?.toDouble()).toFloat().coerceAtMost(1f)
    Box(
        Modifier
            .size(with(LocalDensity.current) { 32.sp.toDp() }.coerceAtMost(44.dp))
            .drawBehind { if (day <= today) drawRing(ios.tint, part, 3.5.dp.toPx()) }
            .clearAndSetSemantics { if (day <= today) contentDescription = spoken },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            "${day.dayOfMonth}", style = MaterialTheme.typography.labelSmall.copy(fontWeight = if (day == today) FontWeight.Bold else FontWeight.Normal),
            color = if (day == today) ios.tint else if (day > today) ios.tertiary else ios.label,
        )
    }
}

@Composable
private fun UnderHeader(text: String) = Text(text, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 4.dp))

@Composable
private fun Trends(trends: List<Trend>) = Card {
    CardHeader(R.drawable.f7_chart_bar, "Trends")
    UnderHeader(if (trends.all { it.up == null }) "The last 30 days" else "The last 30 days compared with the 30 days before")
    trends.chunked(if (LocalRoom.current == Room.Phone) 2 else 4).forEach { line ->
        Row(Modifier.fillMaxWidth().padding(top = 14.dp), Arrangement.spacedBy(12.dp)) { line.forEach { TrendMark(it, Modifier.weight(1f)) } }
    }
}

@Composable
private fun TrendMark(trend: Trend, modifier: Modifier) = Row(modifier.semantics(mergeDescendants = true) { }, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
    val ios = LocalIos.current
    val color = when (trend.up) { true -> ios.green; false -> ios.orange; null -> ios.secondary }
    Box(Modifier.size(36.dp).background(color.copy(alpha = color.alpha * .18f), CircleShape), contentAlignment = Alignment.Center) {
        if (trend.up == null) Icon(painterResource(R.drawable.f7_minus_bold), contentDescription = null, tint = color, modifier = Modifier.size(16.dp))
        else Icon(painterResource(R.drawable.f7_chevron_right_bold), if (trend.up) "Up" else "Down", tint = color, modifier = Modifier.size(18.dp).rotate(if (trend.up) -90f else 90f))
    }
    Column {
        Text(trend.text, style = MaterialTheme.typography.titleLarge, letterSpacing = DigitGap, maxLines = 1)
        Text(trend.name, style = MaterialTheme.typography.bodySmall, color = ios.secondary)
    }
}
