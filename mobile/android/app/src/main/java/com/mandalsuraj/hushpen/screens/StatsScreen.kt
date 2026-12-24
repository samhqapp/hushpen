package com.mandalsuraj.hushpen.screens

import android.content.Context
import android.text.format.DateFormat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.StatsBucket
import com.mandalsuraj.hushpen.data.StatsRange
import com.mandalsuraj.hushpen.data.StatsSummary
import com.mandalsuraj.hushpen.data.Streak
import com.mandalsuraj.hushpen.data.durationParts
import com.mandalsuraj.hushpen.data.wordCount
import com.mandalsuraj.hushpen.ui.BarChart
import com.mandalsuraj.hushpen.ui.BigNumber
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardHeader
import com.mandalsuraj.hushpen.ui.ChartBar
import com.mandalsuraj.hushpen.ui.IosSegments
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.LocalRoom
import com.mandalsuraj.hushpen.ui.Room
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import kotlin.math.roundToInt

/** Words, time saved, streak, and how much ran on this phone. All of it is counted from this phone's own history. */
@Composable
fun StatsScreen(home: HomeViewModel, typingSpeed: Int) {
    val activity by home.activity.collectAsStateWithLifecycle()
    var range by rememberSaveable { mutableStateOf(StatsRange.Week) }
    ListScreen("Stats") {
        Column(Modifier.padding(horizontal = LocalPageFrame.current.side).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
            IosSegments(StatsRange.entries.map { it to it.title }, range, { range = it }, Modifier.widthIn(max = 480.dp).fillMaxWidth())
            activity?.let { all ->
                val today = LocalDate.now()
                val summary = remember(all, range, typingSpeed, today) { StatsSummary(all, range, typingSpeed = typingSpeed) }
                Words(summary)
                if (LocalRoom.current == Room.Phone) {
                    TimeSaved(summary, typingSpeed, Modifier)
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Max), Arrangement.spacedBy(12.dp)) {
                        StreakCard(all, Modifier.weight(1f).fillMaxHeight())
                        OnThisPhone(summary, Modifier.weight(1f).fillMaxHeight())
                    }
                } else {
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Max), Arrangement.spacedBy(12.dp)) {
                        TimeSaved(summary, typingSpeed, Modifier.weight(1f).fillMaxHeight())
                        StreakCard(all, Modifier.weight(1f).fillMaxHeight())
                        OnThisPhone(summary, Modifier.weight(1f).fillMaxHeight())
                    }
                }
            }
        }
    }
}

@Composable
private fun Words(summary: StatsSummary) = Card {
    val context = LocalContext.current
    var picked by remember(summary.range) { mutableStateOf<Int?>(null) }
    val bars = remember(summary) { summary.buckets.mapIndexed { index, bucket -> ChartBar(bucket.words, if (summary.labels(index)) bucket.axisLabel(context, summary.range) else "", bucket.name(context, summary, index)) } }
    BigNumber("%,d".format(summary.words), if (summary.words == 1) "word" else "words")
    Text(summary.caption, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary)
    val spoken = "Words for each ${if (summary.range == StatsRange.Day) "hour" else if (summary.range == StatsRange.Year) "month" else "day"}"
    BarChart(bars, summary.current, picked ?: summary.current, ::wordCount, spoken, { picked = it }, Modifier.padding(top = 12.dp))
}

/** A label under every bar has room only for a week and a year. */
private fun StatsSummary.labels(index: Int) = when (range) {
    StatsRange.Week, StatsRange.Year -> true
    StatsRange.Day -> index % 6 == 0
    StatsRange.Month -> index % 5 == 0
}

/** The hours follow the phone's own clock: 6 PM or 18. */
private fun StatsBucket.axisLabel(context: Context, range: StatsRange) =
    if (range == StatsRange.Day && !DateFormat.is24HourFormat(context)) start.format(DateTimeFormatter.ofPattern("h a")) else label

private fun StatsBucket.name(context: Context, summary: StatsSummary, index: Int): String = when (summary.range) {
    StatsRange.Day -> if (index == summary.current) "This hour" else timeLabel(context, start.toInstant().toEpochMilli())
    StatsRange.Week -> if (index == summary.current) "Today" else start.format(DateTimeFormatter.ofPattern("EEEE"))
    StatsRange.Month -> if (index == summary.current) "Today" else shortDateLabel(context, start.toLocalDate())
    StatsRange.Year -> if (index == summary.current) "This month" else start.format(DateTimeFormatter.ofPattern("MMMM"))
}

@Composable
private fun TimeSaved(summary: StatsSummary, typingSpeed: Int, modifier: Modifier) = Card(modifier) {
    val (saved, unit) = durationParts(summary.savedSeconds)
    CardHeader(R.drawable.f7_timer, "Time saved")
    BigNumber(saved, unit, Modifier.padding(top = 6.dp))
    val text = if (summary.words == 0) "Dictate something and the time you saved shows here."
    else "You spoke for ${durationParts(summary.spokenSeconds).toList().joinToString(" ")}. Typing the same words at $typingSpeed a minute takes ${durationParts(summary.typedSeconds).toList().joinToString(" ")}."
    Text(text, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 2.dp))
}

@Composable
private fun StreakCard(activity: List<Activity>, modifier: Modifier) = Card(modifier.semantics(mergeDescendants = true) { }) {
    val ios = LocalIos.current
    val today = LocalDate.now()
    val streak = remember(activity, today) { Streak(activity) }
    CardHeader(R.drawable.f7_flame, "Streak")
    BigNumber("${streak.days}", if (streak.days == 1) "day" else "days", Modifier.padding(top = 6.dp))
    Row(Modifier.padding(top = 8.dp).widthIn(max = 220.dp).fillMaxWidth(), Arrangement.spacedBy(4.dp)) {
        streak.week.forEach { (_, mark) ->
            Canvas(Modifier.weight(1f).aspectRatio(1f)) {
                drawCircle(if (mark == Streak.Mark.Done) ios.tint else ios.track)
                if (mark == Streak.Mark.Today) drawCircle(ios.tint, (size.minDimension - 2.dp.toPx()) / 2, style = Stroke(2.dp.toPx()))
            }
        }
    }
}

@Composable
private fun OnThisPhone(summary: StatsSummary, modifier: Modifier) = Card(modifier.semantics(mergeDescendants = true) { }) {
    val ios = LocalIos.current
    val part = if (summary.sessions == 0) null else summary.onThisPhone.toFloat() / summary.sessions
    CardHeader(R.drawable.f7_lock_fill, "On this ${deviceKind()}")
    BigNumber(part?.let { "${(it * 100).roundToInt()}" } ?: "\u2013", if (part == null) null else "%", Modifier.padding(top = 6.dp))
    Canvas(Modifier.padding(top = 12.dp).fillMaxWidth().height(6.dp)) {
        val round = CornerRadius(size.height / 2)
        drawRoundRect(ios.track, cornerRadius = round)
        if (part != null && part > 0f) drawRoundRect(ios.tint, size = Size((size.width * part).coerceAtLeast(size.height), size.height), cornerRadius = round)
    }
    Row(Modifier.fillMaxWidth().padding(top = 8.dp), Arrangement.SpaceBetween) {
        Text("%,d of %,d".format(summary.onThisPhone, summary.sessions), style = MaterialTheme.typography.bodySmall, color = ios.secondary, maxLines = 1)
        if (summary.otherDevices > 0) Text("+${summary.otherDevices} ${if (summary.otherDevices == 1) "device" else "devices"}", style = MaterialTheme.typography.bodySmall, color = ios.secondary, maxLines = 1)
    }
}
