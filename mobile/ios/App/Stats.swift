import Foundation

enum StatsRange: String, CaseIterable, Identifiable {
    case day = "Day", week = "Week", month = "Month", year = "Year"

    var id: String { rawValue }

    fileprivate var unit: Calendar.Component {
        switch self {
        case .day: .day
        case .week: .weekOfYear
        case .month: .month
        case .year: .year
        }
    }

    /// How many periods before this one make up the usual one, at most.
    fileprivate var earlier: Int {
        switch self {
        case .day: 28
        case .week: 8
        case .month: 6
        case .year: 3
        }
    }

    fileprivate var before: String {
        switch self {
        case .day: "yesterday"
        case .week: "last week"
        case .month: "last month"
        case .year: "last year"
        }
    }
}

/// What a period of this length comes to at the pace of the time before it. A full ring stands for it.
struct Usual: Equatable {
    let words: Int
    let savedSeconds: Double
    let sessions: Int
}

/// The numbers on Home and Stats, worked out from the phone's own history only. The Android app counts the same way.
struct StatsSummary {
    let range: StatsRange
    /// The first day of the period.
    let start: Date
    /// The words of each day of the period.
    let days: [Int]
    /// The place of today in `days`.
    let today: Int
    /// Days with a dictation.
    let activeDays: Int
    let words: Int
    let savedSeconds: Double
    let sessions: Int
    /// Nil until the time before this period is at least a quarter as long as the period.
    let usual: Usual?
    private let previousWords: Int

    /// The line under the big number: "26% more than last week", from ten times on "12 times as many as last week", or how many dictations the number comes from.
    var caption: String {
        guard previousWords > 0 else { return sessions == 0 ? "No dictations yet" : sessions == 1 ? "1 dictation" : "\(sessions.formatted()) dictations" }
        if words >= previousWords * 10 { return "\(words / previousWords) times as many as \(range.before)" }
        let change = Int((Double(words - previousWords) / Double(previousWords) * 100).rounded())
        return change == 0 ? "Same as \(range.before)" : "\(abs(change))% \(change > 0 ? "more" : "fewer") than \(range.before)"
    }

    init(activity: [HistoryActivity], range: StatsRange, now: Date = Date(), typingSpeed: Int = 40, calendar: Calendar = .current) {
        self.range = range
        let period = calendar.dateInterval(of: range.unit, for: now) ?? DateInterval(start: now, duration: 1)
        let inside = activity.within(period.start, period.end)
        func place(_ date: Date) -> Int { calendar.dateComponents([.day], from: period.start, to: date).day ?? 0 }
        var totals = [Int](repeating: 0, count: max(place(period.end), 1))
        for item in inside {
            let index = place(item.date)
            if totals.indices.contains(index) { totals[index] += Int(item.words) }
        }
        start = period.start
        days = totals
        today = place(now)
        activeDays = Set(inside.map { place($0.date) }).count
        words = inside.words
        savedSeconds = inside.savedSeconds(typingSpeed)
        sessions = inside.count

        func back(_ periods: Int) -> Date { calendar.date(byAdding: range.unit, value: -periods, to: period.start) ?? period.start }
        // Counted by the day, so the few weeks of a first year do not pass for a whole one.
        let since = max(activity.map(\.date).min().map(calendar.startOfDay) ?? period.start, back(range.earlier))
        let past = calendar.dateComponents([.day], from: since, to: period.start).day ?? 0
        if past * 4 < days.count {
            usual = nil
        } else {
            let before = activity.within(since, period.start)
            let share = Double(days.count) / Double(past)
            usual = Usual(words: max(Int((Double(before.words) * share).rounded()), 1), savedSeconds: before.savedSeconds(typingSpeed) * share, sessions: max(Int((Double(before.count) * share).rounded()), 1))
        }

        // The same stretch of the period before: Monday to Friday 9:41 against Monday to Friday 9:41.
        let sameMoment = back(1).addingTimeInterval(now.timeIntervalSince(period.start))
        previousWords = activity.within(back(1), min(sameMoment, period.start)).words
    }
}

/// One number of the last 30 days next to the 30 before. A value is nil without a dictation to count it from.
struct Trend: Identifiable {
    let name: String
    let text: String
    /// Nil when the number stayed the same, or when there is nothing to compare it with.
    let up: Bool?
    var id: String { name }

    init(name: String, value: Double?, before: Double?) {
        self.name = name
        text = Self.shown(value)
        up = if let value, let before, Self.shown(value) != Self.shown(before) { value > before } else { nil }
    }

    private static func shown(_ number: Double?) -> String {
        guard let number else { return "\u{2013}" }
        if number == 0 { return "0" }
        return number < 9.95 ? String(format: "%.1f", number) : Int(number.rounded()).formatted()
    }
}

func trends(_ activity: [HistoryActivity], now: Date = Date(), calendar: Calendar = .current) -> [Trend] {
    func day(_ date: Date, _ days: Int) -> Date { calendar.date(byAdding: .day, value: days, to: calendar.startOfDay(for: date)) ?? date }
    let tomorrow = day(now, 1)
    let first = activity.map(\.date).min().map { day($0, 0) } ?? tomorrow

    /// Days before the first dictation do not count, or a new user's first day would be divided by 30.
    func stretch(_ end: Date) -> [Double?] {
        let start = max(first, day(end, -30))
        guard start < end, let days = calendar.dateComponents([.day], from: start, to: end).day else { return [nil, nil, nil, nil] }
        let inside = activity.within(start, end)
        return [
            Double(inside.words) / Double(days),
            Double(inside.count) / Double(days),
            inside.spokenSeconds > 0 ? Double(inside.words) * 60 / inside.spokenSeconds : nil,
            inside.isEmpty ? nil : inside.spokenSeconds / Double(inside.count),
        ]
    }

    let last = stretch(tomorrow)
    let before = stretch(day(tomorrow, -30))
    return ["Words a day", "Dictations a day", "Words a minute", "Seconds per dictation"].enumerated().map { Trend(name: $1, value: last[$0], before: before[$0]) }
}

/// Days in a row with at least one dictation, counted back from today (or yesterday while today is empty).
struct Streak {
    let days: Int
    let since: Date?

    init(activity: [HistoryActivity], now: Date = Date(), calendar: Calendar = .current) {
        let active = Set(activity.map { calendar.startOfDay(for: $0.date) })
        let today = calendar.startOfDay(for: now)
        var cursor = active.contains(today) ? today : (calendar.date(byAdding: .day, value: -1, to: today) ?? today)
        var count = 0
        var first: Date?
        while active.contains(cursor) {
            count += 1
            first = cursor
            guard let previous = calendar.date(byAdding: .day, value: -1, to: cursor) else { break }
            cursor = previous
        }
        days = count
        since = first
    }
}

/// A length of time as a big number and a small unit: `20` `min`, `45` `s`, `1.5` `h`.
func durationParts(_ seconds: Double) -> (value: String, unit: String) {
    if seconds < 60 { return (String(Int(seconds.rounded())), "s") }
    if seconds < 90 * 60 { return (String(Int((seconds / 60).rounded())), "min") }
    return (String(format: "%.1f", seconds / 3600), "h")
}

extension HistoryActivity {
    var date: Date { Date(timeIntervalSince1970: Double(createdMs) / 1000) }
}

private extension [HistoryActivity] {
    func within(_ start: Date, _ end: Date) -> Self { filter { $0.date >= start && $0.date < end } }
    var words: Int { reduce(0) { $0 + Int($1.words) } }
    var spokenSeconds: Double { reduce(0) { $0 + Double($1.spokenMs) / 1000 } }

    /// How much longer it takes to type the same words than it took to say them.
    func savedSeconds(_ typingSpeed: Int) -> Double {
        typingSpeed > 0 ? Swift.max(0, Double(words) * 60 / Double(typingSpeed) - spokenSeconds) : 0
    }
}
