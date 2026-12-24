package com.mandalsuraj.hushpen.data

import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.ZonedDateTime
import java.time.format.TextStyle
import java.time.temporal.ChronoUnit
import java.time.temporal.TemporalAdjusters
import java.time.temporal.WeekFields
import java.util.Locale
import kotlin.math.roundToInt

/** One dictation as the statistics see it. [device] is empty for this phone. */
data class Activity(val atMs: Long, val words: Int, val spokenMs: Long, val device: String = "")

enum class StatsRange(val title: String, val before: String, internal val unit: ChronoUnit) {
    Day("Day", "yesterday", ChronoUnit.DAYS),
    Week("Week", "last week", ChronoUnit.WEEKS),
    Month("Month", "last month", ChronoUnit.MONTHS),
    Year("Year", "last year", ChronoUnit.YEARS),
}

/** One bar: an hour of a day, a day of a week or month, or a month of a year. */
data class StatsBucket(val start: ZonedDateTime, val label: String, val words: Int)

/** The numbers on Home and Stats, worked out from the phone's own history only. The iPhone app counts the same way. */
class StatsSummary(activity: List<Activity>, val range: StatsRange, now: ZonedDateTime = ZonedDateTime.now(), typingSpeed: Int = 40, private val locale: Locale = Locale.getDefault()) {
    val buckets: List<StatsBucket>
    /** The bar that holds now. */
    val current: Int
    val words: Int
    val previousWords: Int
    val spokenSeconds: Double
    val typedSeconds: Double
    val sessions: Int
    val onThisPhone: Int
    val otherDevices: Int

    init {
        val start = startOf(now)
        val inside = activity.within(start, start.plus(1, range.unit))
        val totals = IntArray(size(start))
        inside.forEach { totals[place(it.time(now), start)] += it.words }
        buckets = totals.mapIndexed { index, words -> bar(start, index).let { StatsBucket(it, label(it), words) } }
        current = place(now, start)
        words = totals.sum()
        spokenSeconds = inside.sumOf { it.spokenMs } / 1000.0
        typedSeconds = if (typingSpeed > 0) words * 60.0 / typingSpeed else 0.0
        sessions = inside.size
        onThisPhone = inside.count { it.device.isEmpty() }
        otherDevices = inside.map { it.device }.filter(String::isNotEmpty).distinct().size
        // The same stretch of the period before: Monday to Friday 9:41 against Monday to Friday 9:41.
        val earlier = startOf(now.minus(1, range.unit))
        val sameMoment = earlier.plus(ChronoUnit.MILLIS.between(start, now), ChronoUnit.MILLIS)
        previousWords = activity.within(earlier, minOf(sameMoment, earlier.plus(1, range.unit))).sumOf { it.words }
    }

    val savedSeconds get() = (typedSeconds - spokenSeconds).coerceAtLeast(0.0)

    /** "+26% on last week so far", from ten times on "12 times last week so far", or nothing without an earlier period to compare with. */
    val comparison: String?
        get() {
            if (previousWords == 0) return null
            if (words >= previousWords * 10L) return "${words / previousWords} times ${range.before} so far"
            val change = ((words - previousWords) * 100.0 / previousWords).roundToInt()
            return "${if (change >= 0) "+" else ""}$change% on ${range.before} so far"
        }

    /** The line under the big number: the comparison, or how many dictations the number comes from. */
    val caption: String
        get() = comparison ?: when (sessions) {
            0 -> "No dictations yet"
            1 -> "1 dictation"
            else -> "%,d dictations".format(sessions)
        }

    private fun startOf(at: ZonedDateTime): ZonedDateTime {
        val day = at.toLocalDate()
        return when (range) {
            StatsRange.Day -> day
            StatsRange.Week -> weekStart(day, locale)
            StatsRange.Month -> day.withDayOfMonth(1)
            StatsRange.Year -> day.withDayOfYear(1)
        }.atStartOfDay(at.zone)
    }

    private fun size(start: ZonedDateTime) = when (range) {
        StatsRange.Day -> 24
        StatsRange.Week -> 7
        StatsRange.Month -> start.toLocalDate().lengthOfMonth()
        StatsRange.Year -> 12
    }

    private fun place(at: ZonedDateTime, start: ZonedDateTime) = when (range) {
        StatsRange.Day -> at.hour
        StatsRange.Week -> ChronoUnit.DAYS.between(start.toLocalDate(), at.toLocalDate()).toInt()
        StatsRange.Month -> at.dayOfMonth - 1
        StatsRange.Year -> at.monthValue - 1
    }

    private fun bar(start: ZonedDateTime, index: Int): ZonedDateTime = when (range) {
        StatsRange.Day -> start.withHour(index)
        StatsRange.Week, StatsRange.Month -> start.plusDays(index.toLong())
        StatsRange.Year -> start.plusMonths(index.toLong())
    }

    private fun label(start: ZonedDateTime) = when (range) {
        StatsRange.Day -> "${start.hour}"
        StatsRange.Week -> start.dayOfWeek.getDisplayName(TextStyle.NARROW, locale)
        StatsRange.Month -> "${start.dayOfMonth}"
        StatsRange.Year -> start.month.getDisplayName(TextStyle.NARROW, locale)
    }
}

/** Days in a row with at least one dictation, counted back from today, or from yesterday while today is empty. */
class Streak(activity: List<Activity>, now: ZonedDateTime = ZonedDateTime.now(), locale: Locale = Locale.getDefault()) {
    /** [Today] is a today that has no dictation yet. */
    enum class Mark { Done, Today, None }

    val days: Int
    val since: LocalDate?
    /** One mark for each day of this week, from its first day. */
    val week: List<Pair<DayOfWeek, Mark>>

    init {
        val active = activity.mapTo(HashSet()) { it.time(now).toLocalDate() }
        val today = now.toLocalDate()
        val run = generateSequence(if (today in active) today else today.minusDays(1)) { it.minusDays(1) }.takeWhile { it in active }.toList()
        days = run.size
        since = run.lastOrNull()
        week = List(7) { weekStart(today, locale).plusDays(it.toLong()) }.map { day ->
            day.dayOfWeek to if (day in active) Mark.Done else if (day == today) Mark.Today else Mark.None
        }
    }
}

private fun weekStart(day: LocalDate, locale: Locale) = day.with(TemporalAdjusters.previousOrSame(WeekFields.of(locale).firstDayOfWeek))

private fun Activity.time(now: ZonedDateTime) = Instant.ofEpochMilli(atMs).atZone(now.zone)

private fun List<Activity>.within(start: ZonedDateTime, end: ZonedDateTime): List<Activity> {
    val range = start.toInstant().toEpochMilli() until end.toInstant().toEpochMilli()
    return filter { it.atMs in range }
}

/** A length of time as a big number and a small unit: 20 min, 45 s, 1.5 h. */
fun durationParts(seconds: Double): Pair<String, String> = when {
    seconds < 60 -> "${seconds.roundToInt()}" to "s"
    seconds < 90 * 60 -> "${(seconds / 60).roundToInt()}" to "min"
    else -> "%.1f".format(seconds / 3600) to "h"
}

/** "7 s" up to a minute, then whole minutes, so a line in the history never grows. */
fun spokenLabel(ms: Long): String {
    val seconds = (ms / 1000.0).roundToInt()
    return if (seconds < 60) "$seconds s" else "${(seconds / 60.0).roundToInt()} min"
}

fun tookLabel(ms: Long): String = "%.1f s".format(ms / 1000.0)

fun wordCount(words: Int) = if (words == 1) "1 word" else "%,d words".format(words)
