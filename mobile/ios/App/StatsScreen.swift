import SwiftUI

/// Three rings against the person's own usual period, this month as a calendar of small rings, and the trends. All of it comes from this phone's history.
struct StatsScreen: View {
    let history: HistoryModel
    let practice: (() -> Void)?
    @AppStorage("typingSpeed") private var typingSpeed = 40
    @State private var range = StatsRange.week
    @Environment(\.horizontalSizeClass) private var width

    var body: some View {
        let wide = width == .regular
        let rings = RingsCard(summary: StatsSummary(activity: history.activity, range: range, typingSpeed: typingSpeed), size: wide ? 184 : 156)
        let month = MonthCard(activity: history.activity)
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if history.loaded && history.activity.isEmpty { FirstDictation(practice: practice) }
                Picker("Range", selection: $range) {
                    ForEach(StatsRange.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 480)
                if wide {
                    HStack(spacing: 12) {
                        rings.card(fill: true)
                        month.card(fill: true)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    rings.card()
                    month.card()
                }
                TrendsCard(trends: trends(history.activity), columns: wide ? 4 : 2).card()
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 16)
        }
        .scrollEdgeFade(over: Color(.systemGroupedBackground))
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Stats")
        .task { await history.refresh() }
    }
}

/// The ring is full when `part` is 1.
private struct Ring {
    let name: String
    let color: Color
    let value: String
    let goal: String
    let part: Double
}

/// Without a goal, in a first period, anything fills a ring.
private func part(_ value: Double, of goal: Double?) -> Double {
    guard let goal, goal > 0 else { return value > 0 ? 1 : 0 }
    return value / goal
}

struct RingsCard: View {
    let summary: StatsSummary
    let size: CGFloat
    /// The three numbers side by side, for a card as wide as an upright iPad.
    var across = false

    var body: some View {
        let rings = rings
        VStack(alignment: .leading, spacing: 0) {
            // Beside the calendar the card is taller than the rings, which stay in its middle.
            Spacer(minLength: 0)
            // A narrow screen gets smaller rings, and large text goes below them.
            ViewThatFits(in: .horizontal) {
                if across {
                    HStack(spacing: 32) {
                        RingStack(rings: rings, size: size)
                        Legend(rings: rings, across: true)
                    }
                }
                HStack(spacing: 22) {
                    RingStack(rings: rings, size: size)
                    Legend(rings: rings)
                }
                HStack(spacing: 16) {
                    RingStack(rings: rings, size: 112)
                    Legend(rings: rings)
                }
                VStack(alignment: .leading, spacing: 16) {
                    RingStack(rings: rings, size: size).frame(maxWidth: .infinity)
                    Legend(rings: rings)
                }
            }
            Spacer(minLength: 0)
            Text(explained).font(.footnote).foregroundStyle(.secondary).padding(.top, 12)
        }
    }

    fileprivate var rings: [Ring] {
        let usual = summary.usual
        let saved = durationParts(summary.savedSeconds)
        let savedGoal = usual.map { durationParts($0.savedSeconds) }
        let third = if summary.range == .day {
            Ring(name: "Dictations", color: .orange, value: summary.sessions.formatted(), goal: usual.map { "of \($0.sessions.formatted())" } ?? "", part: part(Double(summary.sessions), of: usual.map { Double($0.sessions) }))
        } else {
            Ring(name: "Days", color: .orange, value: summary.activeDays.formatted(), goal: "of \(summary.days.count)", part: Double(summary.activeDays) / Double(summary.days.count))
        }
        return [
            Ring(name: "Words", color: .accentColor, value: summary.words.formatted(), goal: usual.map { "of \(short($0.words))" } ?? "", part: part(Double(summary.words), of: usual.map { Double($0.words) })),
            Ring(
                name: "Time saved", color: .green, value: saved.value,
                goal: savedGoal.map { $0.unit == saved.unit ? "of \($0.value) \($0.unit)" : "\(saved.unit) of \($0.value) \($0.unit)" } ?? saved.unit,
                part: part(summary.savedSeconds, of: usual?.savedSeconds)
            ),
            third,
        ]
    }

    /// A usual number is an average, so its thousands say enough.
    private func short(_ goal: Int) -> String { goal < 10_000 ? goal.formatted() : goal.formatted(.number.notation(.compactName)) }

    private var explained: String {
        let period = summary.range.rawValue.lowercased()
        if summary.usual != nil { return "A ring is full when you match your average \(period)." }
        if summary.sessions == 0 { return "No dictations in this period yet." }
        return summary.range == .day ? "From tomorrow, the rings compare each day with your average day." : "From next \(period), the rings compare with your average \(period)."
    }
}

/// The same rings the size of an icon, for the closed row on Home.
struct SmallRings: View {
    let summary: StatsSummary

    var body: some View { RingStack(rings: RingsCard(summary: summary, size: 38).rings, size: 38, gap: 1) }
}

private struct Legend: View {
    let rings: [Ring]
    var across = false

    var body: some View {
        let layout = across ? AnyLayout(HStackLayout(alignment: .top, spacing: 12)) : AnyLayout(VStackLayout(alignment: .leading, spacing: 10))
        layout {
            ForEach(Array(rings.enumerated()), id: \.offset) { _, ring in
                VStack(alignment: .leading, spacing: 0) {
                    Text(ring.name).font(.subheadline.weight(.semibold)).foregroundStyle(ring.color)
                    HStack(alignment: .firstTextBaseline, spacing: 5) {
                        Text(ring.value).font(.title3.bold())
                        Text(ring.goal).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                .lineLimit(1)
                .frame(maxWidth: across ? .infinity : nil, alignment: .leading)
                .accessibilityElement(children: .combine)
            }
        }
    }
}

private struct RingStack: View {
    let rings: [Ring]
    let size: CGFloat
    var gap: CGFloat = 3
    @State private var drawn = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let line = size * 0.112
        let parts = rings.map { drawn ? $0.part : 0 }
        ZStack {
            ForEach(Array(rings.enumerated()), id: \.offset) { index, ring in
                RingMark(color: ring.color, part: parts[index], line: line).padding(CGFloat(index) * (line + gap))
            }
        }
        .frame(width: size, height: size)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.6), value: parts)
        .onAppear { drawn = true }
        .accessibilityHidden(true)
    }
}

/// A ring that is full at 1. What goes past it lies over it in a lighter color.
private struct RingMark: View {
    let color: Color
    let part: Double
    let line: CGFloat

    var body: some View {
        let style = StrokeStyle(lineWidth: line, lineCap: .round)
        ZStack {
            Circle().stroke(color.opacity(0.18), style: style)
            Lap(part: part, number: 0).stroke(color, style: style)
            Lap(part: part, number: 1).stroke(color.mix(with: .white, by: 0.3, in: .device), style: style)
        }
        .padding(line / 2)
    }
}

/// One turn around the ring, from the top. The second one starts when the first is full, also while the ring still fills.
private struct Lap: Shape {
    var part: Double
    let number: Int
    var animatableData: Double {
        get { part }
        set { part = newValue }
    }

    func path(in rect: CGRect) -> Path {
        let share = min(max(part - Double(number), 0), 1)
        guard share > 0 else { return Path() }
        return Path { $0.addArc(center: CGPoint(x: rect.midX, y: rect.midY), radius: rect.width / 2, startAngle: .degrees(-90), endAngle: .degrees(-90 + 360 * share), clockwise: false) }
    }
}

/// This month as a calendar. A day's ring is full at the words of a usual day.
private struct MonthCard: View {
    let activity: [HistoryActivity]

    var body: some View {
        let calendar = Calendar.current
        let month = StatsSummary(activity: activity, range: .month)
        let usual = StatsSummary(activity: activity, range: .day).usual.map { Double($0.words) }
        let streak = Streak(activity: activity).days
        let before = (calendar.component(.weekday, from: month.start) - calendar.firstWeekday + 7) % 7
        VStack(alignment: .leading, spacing: 4) {
            CardHeader(symbol: "flame", title: month.start.formatted(.dateTime.month(.wide)))
            Text(streak == 0 ? "No days in a row yet" : streak == 1 ? "1 day in a row" : "\(streak) days in a row").font(.subheadline).foregroundStyle(.secondary)
            Grid(horizontalSpacing: 0, verticalSpacing: 8) {
                GridRow {
                    ForEach(0..<7, id: \.self) { place in
                        Text(calendar.veryShortStandaloneWeekdaySymbols[(calendar.firstWeekday - 1 + place) % 7]).frame(maxWidth: .infinity)
                    }
                }
                .font(.caption2.weight(.medium)).foregroundStyle(.secondary).accessibilityHidden(true)
                ForEach(0..<(before + month.days.count + 6) / 7, id: \.self) { week in
                    GridRow {
                        ForEach(0..<7, id: \.self) { place in
                            let index = week * 7 + place - before
                            if month.days.indices.contains(index) {
                                DayRing(day: calendar.date(byAdding: .day, value: index, to: month.start) ?? month.start, number: index + 1, place: index - month.today, words: month.days[index], usual: usual)
                                    .frame(maxWidth: .infinity)
                            } else {
                                Color.clear.gridCellUnsizedAxes([.horizontal, .vertical])
                            }
                        }
                    }
                }
            }
            .padding(.top, 6)
        }
    }
}

private struct DayRing: View {
    let day: Date
    let number: Int
    /// Days from today: 0 is today, and more than 0 has not come yet.
    let place: Int
    let words: Int
    let usual: Double?
    @ScaledMetric(relativeTo: .caption2) private var size: CGFloat = 32

    var body: some View {
        Text(String(number))
            .font(.caption2.weight(place == 0 ? .bold : .regular))
            .foregroundStyle(place == 0 ? AnyShapeStyle(.tint) : place > 0 ? AnyShapeStyle(.tertiary) : AnyShapeStyle(.primary))
            .frame(width: min(size, 44), height: min(size, 44))
            .background { if place <= 0 { RingMark(color: .accentColor, part: min(part(Double(words), of: usual), 1), line: 3.5) } }
            .accessibilityElement()
            .accessibilityLabel("\(day.formatted(.dateTime.day().month(.wide))), \(wordCount(UInt32(words)))")
            .accessibilityHidden(place > 0)
    }
}

private struct TrendsCard: View {
    let trends: [Trend]
    let columns: Int
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            CardHeader(symbol: "chart.bar", title: "Trends")
            Text(trends.allSatisfy { $0.up == nil } ? "The last 30 days" : "The last 30 days compared with the 30 days before").font(.subheadline).foregroundStyle(.secondary)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12, alignment: .leading), count: type.isAccessibilitySize ? 1 : columns), spacing: 14) {
                ForEach(trends) { TrendMark(trend: $0) }
            }
            .padding(.top, 10)
        }
    }
}

private struct TrendMark: View {
    let trend: Trend

    var body: some View {
        let color: Color = trend.up.map { $0 ? .green : .orange } ?? .secondary
        HStack(spacing: 10) {
            Image(systemName: trend.up.map { $0 ? "chevron.up" : "chevron.down" } ?? "minus")
                .font(.system(size: 15, weight: .bold)).foregroundStyle(color)
                .frame(width: 36, height: 36)
                .background(color.opacity(0.18), in: Circle())
                .accessibilityLabel(trend.up.map { $0 ? "Up" : "Down" } ?? "")
            VStack(alignment: .leading, spacing: 0) {
                Text(trend.text).font(.title3.bold())
                Text(trend.name).font(.footnote).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}
