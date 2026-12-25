package com.mandalsuraj.hushpen.data

import java.time.Instant
import java.time.LocalDate
import java.time.ZonedDateTime
import java.time.temporal.ChronoUnit
import java.time.temporal.TemporalAdjusters
import java.time.temporal.WeekFields
import java.util.Locale
import kotlin.math.roundToInt

/** One dictation as the statistics see it. */
data class Activity(val atMs: Long, val words: Int, val spokenMs: Long)

/** [earlier] is how many periods before this one make up the usual one, at most. */
enum class StatsRange(val title: String, val before: String, internal val unit: ChronoUnit, internal val earlier: Int) {
    Day("Day", "yesterday", ChronoUnit.DAYS, 28),
    Week("Week", "last week", ChronoUnit.WEEKS, 8),
    Month("Month", "last month", ChronoUnit.MONTHS, 6),
    Year("Year", "last year", ChronoUnit.YEARS, 3),
}

/** What a period of this length comes to at the pace of the time before it. A full ring stands for it. */
data class Usual(val words: Int, val savedSeconds: Double, val sessions: Int)

/** The numbers on Home and Stats, worked out from the phone's own history only. The iPhone app counts the same way. */
class StatsSummary(activity: List<Activity>, val range: StatsRange, now: ZonedDateTime = ZonedDateTime.now(), typingSpeed: Int = 40, private val locale: Locale = Locale.getDefault()) {
    /** The first day of the period. */
    val start: LocalDate
    /** The words of each day of the period. */
    val days: List<Int>
    /** The place of today in [days]. */
    val today: Int
    /** Days with a dictation. */
    val activeDays: Int
    val words: Int
    val savedSeconds: Double
    val sessions: Int
    /** Null until the time before this period is at least a quarter as long as the period. */
    val usual: Usual?
    private val previousWords: Int

    init {
        val from = startOf(now)
        val to = from.plus(1, range.unit)
        val inside = activity.within(from, to)
        start = from.toLocalDate()
        fun place(day: LocalDate) = ChronoUnit.DAYS.between(start, day).toInt()
        val totals = IntArray(place(to.toLocalDate()))
        inside.forEach { totals[place(it.day(now))] += it.words }
        days = totals.toList()
        today = place(now.toLocalDate())
        activeDays = inside.distinctBy { it.day(now) }.size
        words = inside.sumOf { it.words }
        savedSeconds = inside.savedSeconds(typingSpeed)
        sessions = inside.size

        // Counted by the day, so the few weeks of a first year do not pass for a whole one.
        val since = maxOf(activity.minByOrNull { it.atMs }?.day(now) ?: start, start.minus(range.earlier.toLong(), range.unit))
        val past = ChronoUnit.DAYS.between(since, start)
        usual = if (past * 4 < days.size) null else activity.within(since.atStartOfDay(now.zone), from).let { before ->
            val share = days.size.toDouble() / past
            Usual((before.sumOf { it.words } * share).roundToInt().coerceAtLeast(1), before.savedSeconds(typingSpeed) * share, (before.size * share).roundToInt().coerceAtLeast(1))
        }

        // The same stretch of the period before: Monday to Friday 9:41 against Monday to Friday 9:41.
        val earlier = startOf(now.minus(1, range.unit))
        val sameMoment = earlier.plus(ChronoUnit.MILLIS.between(from, now), ChronoUnit.MILLIS)
        previousWords = activity.within(earlier, minOf(sameMoment, earlier.plus(1, range.unit))).sumOf { it.words }
    }

    /** The line under the big number: "+26% on last week", from ten times on "12 times last week", or how many dictations the number comes from. */
    val caption: String
        get() {
            if (previousWords == 0) return when (sessions) {
                0 -> "No dictations yet"
                1 -> "1 dictation"
                else -> "%,d dictations".format(sessions)
            }
            if (words >= previousWords * 10L) return "${words / previousWords} times ${range.before}"
            val change = ((words - previousWords) * 100.0 / previousWords).roundToInt()
            return "${if (change >= 0) "+" else ""}$change% on ${range.before}"
        }

    private fun startOf(at: ZonedDateTime): ZonedDateTime {
        val day = at.toLocalDate()
        return when (range) {
            StatsRange.Day -> day
            StatsRange.Week -> day.with(TemporalAdjusters.previousOrSame(WeekFields.of(locale).firstDayOfWeek))
            StatsRange.Month -> day.withDayOfMonth(1)
            StatsRange.Year -> day.withDayOfYear(1)
        }.atStartOfDay(at.zone)
    }
}

/** One number of the last 30 days next to the 30 before. A value is null without a dictation to count it from. */
class Trend(val name: String, value: Double?, before: Double?) {
    val text = shown(value)

    /** Null when the number stayed the same, or when there is nothing to compare it with. */
    val up: Boolean? = if (value == null || before == null || text == shown(before)) null else value > before

    private fun shown(number: Double?) = when {
        number == null -> "\u2013"
        number == 0.0 -> "0"
        number < 9.95 -> "%.1f".format(number)
        else -> "%,d".format(number.roundToInt())
    }
}

fun trends(activity: List<Activity>, now: ZonedDateTime = ZonedDateTime.now()): List<Trend> {
    val tomorrow = now.toLocalDate().plusDays(1)
    val first = activity.minByOrNull { it.atMs }?.day(now) ?: tomorrow

    /** Days before the first dictation do not count, or a new user's first day would be divided by 30. */
    fun stretch(end: LocalDate): List<Double?> {
        val start = maxOf(first, end.minusDays(30))
        val days = ChronoUnit.DAYS.between(start, end)
        if (days <= 0) return List(4) { null }
        val inside = activity.within(start.atStartOfDay(now.zone), end.atStartOfDay(now.zone))
        val words = inside.sumOf { it.words }.toDouble()
        val spokenMs = inside.sumOf { it.spokenMs }
        return listOf(
            words / days,
            inside.size.toDouble() / days,
            if (spokenMs > 0) words * 60_000 / spokenMs else null,
            if (inside.isNotEmpty()) spokenMs / 1000.0 / inside.size else null,
        )
    }

    val last = stretch(tomorrow)
    val before = stretch(tomorrow.minusDays(30))
    return listOf("Words a day", "Dictations a day", "Words a minute", "Seconds per dictation").mapIndexed { index, name -> Trend(name, last[index], before[index]) }
}

/** Days in a row with at least one dictation, counted back from today, or from yesterday while today is empty. */
class Streak(activity: List<Activity>, now: ZonedDateTime = ZonedDateTime.now()) {
    val days: Int
    val since: LocalDate?

    init {
        val active = activity.mapTo(HashSet()) { it.day(now) }
        val today = now.toLocalDate()
        val run = generateSequence(if (today in active) today else today.minusDays(1)) { it.minusDays(1) }.takeWhile { it in active }.toList()
        days = run.size
        since = run.lastOrNull()
    }
}

private fun Activity.day(now: ZonedDateTime): LocalDate = Instant.ofEpochMilli(atMs).atZone(now.zone).toLocalDate()

private fun List<Activity>.within(start: ZonedDateTime, end: ZonedDateTime): List<Activity> {
    val range = start.toInstant().toEpochMilli() until end.toInstant().toEpochMilli()
    return filter { it.atMs in range }
}

/** How much longer it takes to type the same words than it took to say them. */
private fun List<Activity>.savedSeconds(typingSpeed: Int) =
    if (typingSpeed <= 0) 0.0 else (sumOf { it.words } * 60.0 / typingSpeed - sumOf { it.spokenMs } / 1000.0).coerceAtLeast(0.0)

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
