package com.mandalsuraj.hushpen.data

import com.mandalsuraj.hushpen.data.Streak.Mark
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

    private fun item(time: ZonedDateTime, words: Int, spoken: Long = 7_000, device: String = "") = Activity(time.toInstant().toEpochMilli(), words, spoken, device)

    private fun summary(activity: List<Activity>, range: StatsRange) = StatsSummary(activity, range, now, 40, Locale.UK)

    @Test fun aWeekCountsWordsPerDayAndComparesWithLastWeekSoFar() {
        val week = summary(
            listOf(
                item(at(2026, 11, 9), 232), item(at(2026, 11, 11), 362), item(at(2026, 11, 13, 9, 12), 57),
                item(at(2026, 11, 2), 400), item(at(2026, 11, 4), 200), item(at(2026, 11, 7), 900),
            ),
            StatsRange.Week,
        )
        assertEquals(listOf(232, 0, 362, 0, 57, 0, 0), week.buckets.map { it.words })
        assertEquals(listOf("M", "T", "W", "T", "F", "S", "S"), week.buckets.map { it.label })
        assertEquals(4, week.current)
        assertEquals(651, week.words)
        // Last week up to the same moment is Monday to Friday 09:41: 400 + 200, not the 900 words of Saturday.
        assertEquals(600, week.previousWords)
        assertEquals("+9% on last week so far", week.comparison)
    }

    @Test fun aFirstWeekAndAHugeRiseReadAsWords() {
        val first = summary(listOf(item(at(2026, 11, 10), 5), item(at(2026, 11, 11), 6)), StatsRange.Week)
        assertEquals("2 dictations", first.caption)
        val rise = summary(listOf(item(at(2026, 11, 3), 10), item(at(2026, 11, 10), 129)), StatsRange.Week)
        assertEquals("12 times last week so far", rise.caption)
        assertEquals("No dictations yet", summary(emptyList(), StatsRange.Week).caption)
    }

    @Test fun timeSavedIsTypingTimeMinusSpokenTime() {
        val week = summary(listOf(item(at(2026, 11, 13, 8), 80, 30_000)), StatsRange.Week)
        assertEquals(120.0, week.typedSeconds, 0.0)
        assertEquals(30.0, week.spokenSeconds, 0.0)
        assertEquals(90.0, week.savedSeconds, 0.0)
        assertEquals("2" to "min", durationParts(week.savedSeconds))
        assertEquals("45" to "s", durationParts(45.0))
        assertEquals("1.5" to "h", durationParts(5400.0))
    }

    @Test fun aDayAMonthAndAYearHaveTheirOwnBars() {
        val activity = listOf(item(at(2026, 11, 13, 8, 5), 5), item(at(2026, 11, 13, 8, 50), 7), item(at(2026, 3, 1), 11))
        val day = summary(activity, StatsRange.Day)
        assertEquals(24, day.buckets.size)
        assertEquals(12, day.buckets[8].words)
        assertEquals(9, day.current)
        val month = summary(activity, StatsRange.Month)
        assertEquals(30, month.buckets.size)
        assertEquals(12, month.buckets[12].words)
        val year = summary(activity, StatsRange.Year)
        assertEquals(12, year.buckets.size)
        assertEquals(11, year.buckets[2].words)
        assertEquals(23, year.words)
    }

    @Test fun otherDevicesCountOnlyWhenTheHistoryHasThem() {
        val week = summary(listOf(item(at(2026, 11, 13, 8), 3), item(at(2026, 11, 13, 9), 3, device = "Kitchen iPad")), StatsRange.Week)
        assertEquals(listOf(2, 1, 1), listOf(week.sessions, week.onThisPhone, week.otherDevices))
        val alone = summary(listOf(item(at(2026, 11, 13, 8), 3)), StatsRange.Week)
        assertEquals(listOf(1, 1, 0), listOf(alone.sessions, alone.onThisPhone, alone.otherDevices))
        assertNull(summary(emptyList(), StatsRange.Week).comparison)
    }

    @Test fun aStreakCountsDaysInARowFromTodayOrYesterday() {
        val run = listOf(at(2026, 11, 13), at(2026, 11, 12), at(2026, 11, 11), at(2026, 11, 9)).map { item(it, 1) }
        val streak = Streak(run, now, Locale.UK)
        assertEquals(3, streak.days)
        assertEquals(LocalDate.of(2026, 11, 11), streak.since)
        assertEquals(listOf(Mark.Done, Mark.None, Mark.Done, Mark.Done, Mark.Done, Mark.None, Mark.None), streak.week.map { it.second })
        val untilYesterday = Streak(listOf(item(at(2026, 11, 12), 1)), now, Locale.UK)
        assertEquals(1, untilYesterday.days)
        assertEquals(Mark.Today, untilYesterday.week[4].second)
        assertEquals(0, Streak(emptyList(), now, Locale.UK).days)
    }

    @Test fun aHistoryLineShortensLongReadingsButKeepsTimeAndWords() {
        assertEquals("7 s", spokenLabel(7_000))
        assertEquals("2 min", spokenLabel(125_000))
        assertEquals("1.4 s", tookLabel(1_400))
        assertEquals("1 word", wordCount(1))
        assertEquals("16 words", wordCount(16))
    }
}
