import XCTest
@testable import Hushpen

/// The same cases as the Android app's StatsTest, so both count alike.
final class StatsTests: XCTestCase {
    private var calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        calendar.firstWeekday = 2
        return calendar
    }()

    /// Friday 13 November 2026, 09:41.
    private var now: Date { date(2026, 11, 13, 9, 41) }

    private func date(_ year: Int, _ month: Int, _ day: Int, _ hour: Int = 12, _ minute: Int = 0) -> Date {
        calendar.date(from: DateComponents(year: year, month: month, day: day, hour: hour, minute: minute))!
    }

    private func item(_ date: Date, words: UInt32, spoken: UInt64 = 7_000) -> HistoryActivity {
        HistoryActivity(createdMs: Int64(date.timeIntervalSince1970 * 1000), words: words, spokenMs: spoken, device: "")
    }

    private func summary(_ activity: [HistoryActivity], _ range: StatsRange) -> StatsSummary {
        StatsSummary(activity: activity, range: range, now: now, typingSpeed: 40, calendar: calendar)
    }

    func testAWeekCountsWordsPerDayAndComparesWithTheSameStretchOfLastWeek() {
        let week = summary([
            item(date(2026, 11, 9), words: 232), item(date(2026, 11, 11), words: 362), item(date(2026, 11, 13, 9, 12), words: 57),
            item(date(2026, 11, 2), words: 400), item(date(2026, 11, 4), words: 200), item(date(2026, 11, 7), words: 900),
        ], .week)
        XCTAssertEqual(week.days, [232, 0, 362, 0, 57, 0, 0])
        XCTAssertEqual(week.today, 4)
        XCTAssertEqual(week.activeDays, 3)
        XCTAssertEqual(week.words, 651)
        // Last week up to the same moment is Monday to Friday 09:41: 400 + 200, not the 900 words of Saturday.
        XCTAssertEqual(week.caption, "9% more than last week")
    }

    func testAFirstWeekAndAHugeRiseReadAsWords() {
        let today = item(date(2026, 11, 13, 8), words: 120)
        XCTAssertEqual(summary([], .week).caption, "No dictations yet")
        XCTAssertEqual(summary([today], .week).caption, "1 dictation")
        XCTAssertEqual(summary([today, today], .week).caption, "2 dictations")
        XCTAssertEqual(summary([today, item(date(2026, 11, 3), words: 10)], .week).caption, "12 times as many as last week")
        XCTAssertEqual(summary([today, item(date(2026, 11, 3), words: 20)], .week).caption, "500% more than last week")
        XCTAssertEqual(summary([today, item(date(2026, 11, 3), words: 240)], .week).caption, "50% fewer than last week")
        XCTAssertEqual(summary([today, item(date(2026, 11, 3), words: 120)], .week).caption, "Same as last week")
    }

    func testTimeSavedIsTypingTimeMinusSpokenTime() {
        let week = summary([item(date(2026, 11, 13, 8), words: 80, spoken: 30_000)], .week)
        XCTAssertEqual(week.savedSeconds, 90)
        XCTAssertEqual(durationParts(week.savedSeconds).unit, "min")
        XCTAssertEqual(durationParts(45).value, "45")
        XCTAssertEqual(summary([item(date(2026, 11, 13, 8), words: 1, spoken: 30_000)], .week).savedSeconds, 0)
    }

    func testADayAMonthAndAYearCountTheirOwnDays() {
        let activity = [item(date(2026, 11, 13, 8, 5), words: 5), item(date(2026, 11, 13, 8, 50), words: 7), item(date(2026, 3, 1), words: 11)]
        let day = summary(activity, .day)
        XCTAssertEqual(day.days, [12])
        XCTAssertEqual([day.today, day.activeDays, day.sessions], [0, 1, 2])
        let month = summary(activity, .month)
        XCTAssertEqual(month.start, date(2026, 11, 1, 0))
        XCTAssertEqual(month.days.count, 30)
        XCTAssertEqual(month.days[month.today], 12)
        let year = summary(activity, .year)
        XCTAssertEqual(year.days.count, 365)
        XCTAssertEqual([year.words, year.activeDays], [23, 2])
    }

    func testAFullRingIsTheAverageOfTheEarlierWeeksBackToTheFirstDictation() {
        let thisWeek = item(date(2026, 11, 10), words: 500)
        XCTAssertNil(summary([thisWeek], .week).usual)
        XCTAssertNil(summary([], .week).usual)
        let twoWeeks = [item(date(2026, 10, 26), words: 100), item(date(2026, 11, 2), words: 100), item(date(2026, 11, 3), words: 100), item(date(2026, 11, 7), words: 100)]
        // 400 words take 600 s to type and took 28 s to say, over two weeks.
        XCTAssertEqual(summary(twoWeeks + [thisWeek], .week).usual, Usual(words: 200, savedSeconds: 286, sessions: 2))
        // Only the last eight weeks count: the 9000 words of May are out, and the weeks without a dictation are in.
        XCTAssertEqual(summary([item(date(2026, 5, 4), words: 9000)] + twoWeeks, .week).usual, Usual(words: 50, savedSeconds: 71.5, sessions: 1))
    }

    func testAFirstYearThatBeganLateIsNotTakenForAWholeOne() {
        // 920 words in the 92 days from October on are 10 a day, 3650 in a year.
        XCTAssertEqual(summary([item(date(2025, 10, 1), words: 920)], .year).usual?.words, 3_650)
        XCTAssertNil(summary([item(date(2025, 12, 22), words: 920)], .year).usual)
    }

    func testTrendsCompareThirtyDaysWithTheThirtyBefore() {
        func read(_ activity: [HistoryActivity]) -> [String] {
            trends(activity, now: now, calendar: calendar).map { "\($0.text) \($0.up.map { $0 ? "up" : "down" } ?? "same")" }
        }
        let recent = [item(date(2026, 10, 20), words: 60, spoken: 30_000), item(date(2026, 11, 13, 8), words: 90, spoken: 30_000)]
        // The first dictation is from 20 September, so the stretch before has 25 days: 60 words are 2.4 a day.
        XCTAssertEqual(read([item(date(2026, 9, 20), words: 60, spoken: 30_000)] + recent), ["5.0 up", "0.1 up", "150 up", "30 same"])
        // A new user: three days, and nothing to compare them with.
        XCTAssertEqual(read([item(date(2026, 11, 11), words: 90, spoken: 30_000)]), ["30 same", "0.3 same", "180 same", "30 same"])
        XCTAssertEqual(read([]), Array(repeating: "\u{2013} same", count: 4))
        // Nothing in the last 30 days: no words, and no speed to speak of.
        XCTAssertEqual(read([item(date(2026, 10, 14), words: 900, spoken: 30_000)]), ["0 down", "0 down", "\u{2013} same", "\u{2013} same"])
    }

    func testStreakCountsDaysInARowFromTodayOrYesterday() {
        let run = [date(2026, 11, 13), date(2026, 11, 12), date(2026, 11, 11), date(2026, 11, 9)].map { item($0, words: 1) }
        let streak = Streak(activity: run, now: now, calendar: calendar)
        XCTAssertEqual(streak.days, 3)
        XCTAssertEqual(streak.since, calendar.startOfDay(for: date(2026, 11, 11)))
        XCTAssertEqual(Streak(activity: [item(date(2026, 11, 12), words: 1)], now: now, calendar: calendar).days, 1)
        XCTAssertEqual(Streak(activity: [], now: now, calendar: calendar).days, 0)
    }

    func testHistoryLineShortensLongStatsButKeepsTimeAndWords() {
        XCTAssertEqual(spokenLabel(7_000), "7 s")
        XCTAssertEqual(spokenLabel(125_000), "2 min")
        XCTAssertEqual(tookLabel(1_400), "1.4 s")
        XCTAssertEqual(wordCount(1), "1 word")
        XCTAssertEqual(wordCount(16), "16 words")
    }
}
