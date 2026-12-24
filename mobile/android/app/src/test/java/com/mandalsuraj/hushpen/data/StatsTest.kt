package com.mandalsuraj.hushpen.data

import java.time.LocalDate
import java.time.ZoneId
import java.time.ZonedDateTime
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The same cases as the iPhone app's StatsTests, so both count alike. */
class StatsTest {
    private val zone = ZoneId.of("UTC")

    /** Friday 13 November 2026, 09:41. */
    private val now = at(2026, 11, 13, 9, 41)

    private fun at(year: Int, month: Int, day: Int, hour: Int = 12, minute: Int = 0): ZonedDateTime = ZonedDateTime.of(year, month, day, hour, minute, 0, 0, zone)

    private fun item(time: ZonedDateTime, words: Int, spoken: Long = 7_000) = Activity(time.toInstant().toEpochMilli(), words, spoken)

    private fun summary(activity: List<Activity>, range: StatsRange) = StatsSummary(activity, range, now, 40, Locale.UK)

    @Test fun aWeekCountsWordsPerDayAndComparesWithTheSameStretchOfLastWeek() {
        val week = summary(
            listOf(
                item(at(2026, 11, 9), 232), item(at(2026, 11, 11), 362), item(at(2026, 11, 13, 9, 12), 57),
                item(at(2026, 11, 2), 400), item(at(2026, 11, 4), 200), item(at(2026, 11, 7), 900),
            ),
            StatsRange.Week,
        )
        assertEquals(listOf(232, 0, 362, 0, 57, 0, 0), week.days)
        assertEquals(4, week.today)
        assertEquals(3, week.activeDays)
        assertEquals(651, week.words)
        // Last week up to the same moment is Monday to Friday 09:41: 400 + 200, not the 900 words of Saturday.
        assertEquals("+9% on last week", week.caption)
    }

    @Test fun aFirstWeekAndAHugeRiseReadAsWords() {
        val first = summary(listOf(item(at(2026, 11, 10), 5), item(at(2026, 11, 11), 6)), StatsRange.Week)
        assertEquals("2 dictations", first.caption)
        val rise = summary(listOf(item(at(2026, 11, 3), 10), item(at(2026, 11, 10), 129)), StatsRange.Week)
        assertEquals("12 times last week", rise.caption)
        assertEquals("No dictations yet", summary(emptyList(), StatsRange.Week).caption)
    }

    @Test fun timeSavedIsTypingTimeMinusSpokenTime() {
        val week = summary(listOf(item(at(2026, 11, 13, 8), 80, 30_000)), StatsRange.Week)
        assertEquals(90.0, week.savedSeconds, 0.0)
        assertEquals("2" to "min", durationParts(week.savedSeconds))
        assertEquals("45" to "s", durationParts(45.0))
        assertEquals("1.5" to "h", durationParts(5400.0))
        assertEquals(0.0, summary(listOf(item(at(2026, 11, 13, 8), 1, 30_000)), StatsRange.Week).savedSeconds, 0.0)
    }

    @Test fun aDayAMonthAndAYearCountTheirOwnDays() {
        val activity = listOf(item(at(2026, 11, 13, 8, 5), 5), item(at(2026, 11, 13, 8, 50), 7), item(at(2026, 3, 1), 11))
        val day = summary(activity, StatsRange.Day)
        assertEquals(listOf(12), day.days)
        assertEquals(listOf(0, 1, 2), listOf(day.today, day.activeDays, day.sessions))
        val month = summary(activity, StatsRange.Month)
        assertEquals(LocalDate.of(2026, 11, 1), month.start)
        assertEquals(30, month.days.size)
        assertEquals(12, month.days[month.today])
        val year = summary(activity, StatsRange.Year)
        assertEquals(365, year.days.size)
        assertEquals(listOf(23, 2), listOf(year.words, year.activeDays))
    }

    @Test fun aFullRingIsTheAverageOfTheEarlierWeeksBackToTheFirstDictation() {
        val thisWeek = item(at(2026, 11, 10), 500)
        assertNull(summary(listOf(thisWeek), StatsRange.Week).usual)
        assertNull(summary(emptyList(), StatsRange.Week).usual)
        val twoWeeks = listOf(item(at(2026, 10, 26), 100), item(at(2026, 11, 2), 100), item(at(2026, 11, 3), 100), item(at(2026, 11, 7), 100))
        // 400 words take 600 s to type and took 28 s to say, over two weeks.
        assertEquals(Usual(200, 286.0, 2), summary(twoWeeks + thisWeek, StatsRange.Week).usual)
        // Only the last eight weeks count: the 9000 words of May are out, and the weeks without a dictation are in.
        assertEquals(Usual(50, 71.5, 1), summary(listOf(item(at(2026, 5, 4), 9000)) + twoWeeks, StatsRange.Week).usual)
    }

    @Test fun aFirstYearThatBeganLateIsNotTakenForAWholeOne() {
        // 920 words in the 92 days from October on are 10 a day, 3650 in a year.
        assertEquals(3_650, summary(listOf(item(at(2025, 10, 1), 920)), StatsRange.Year).usual?.words)
        assertNull(summary(listOf(item(at(2025, 12, 22), 920)), StatsRange.Year).usual)
    }

    @Test fun trendsCompareThirtyDaysWithTheThirtyBefore() {
        fun read(vararg activity: Activity) = trends(activity.toList(), now).map { it.text to it.up }
        val recent = arrayOf(item(at(2026, 10, 20), 60, 30_000), item(at(2026, 11, 13, 8), 90, 30_000))
        // The first dictation is from 20 September, so the stretch before has 25 days: 60 words are 2.4 a day.
        assertEquals(listOf("5.0" to true, "0.1" to true, "150" to true, "30" to null), read(item(at(2026, 9, 20), 60, 30_000), *recent))
        // A new user: three days, and nothing to compare them with.
        assertEquals(listOf("30" to null, "0.3" to null, "180" to null, "30" to null), read(item(at(2026, 11, 11), 90, 30_000)))
        assertEquals(List(4) { "\u2013" to null }, read())
        // Nothing in the last 30 days: no words, and no speed to speak of.
        assertEquals(listOf("0" to false, "0" to false, "\u2013" to null, "\u2013" to null), read(item(at(2026, 10, 14), 900, 30_000)))
    }

    @Test fun aStreakCountsDaysInARowFromTodayOrYesterday() {
        val run = listOf(at(2026, 11, 13), at(2026, 11, 12), at(2026, 11, 11), at(2026, 11, 9)).map { item(it, 1) }
        val streak = Streak(run, now)
        assertEquals(3, streak.days)
        assertEquals(LocalDate.of(2026, 11, 11), streak.since)
        assertEquals(1, Streak(listOf(item(at(2026, 11, 12), 1)), now).days)
        assertEquals(0, Streak(emptyList(), now).days)
    }

    @Test fun aHistoryLineShortensLongReadingsButKeepsTimeAndWords() {
        assertEquals("7 s", spokenLabel(7_000))
        assertEquals("2 min", spokenLabel(125_000))
        assertEquals("1.4 s", tookLabel(1_400))
        assertEquals("1 word", wordCount(1))
        assertEquals("16 words", wordCount(16))
    }
}
