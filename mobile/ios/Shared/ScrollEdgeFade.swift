import SwiftUI

extension View {
    /// Fades scroll content into whatever sits behind it over 20 pt at each edge with more content past it, and is
    /// gone at the end. Apply to a ScrollView or List, before its background. A mask: paint only, no layout or
    /// hit-test change.
    func scrollEdgeFade() -> some View {
        modifier(ScrollEdgeFadeMask())
    }
}

extension View {
    /// The same look over one even color, `ground`. A mask draws the whole page a second time in every picture of a
    /// scroll. Two strips of the ground over its ends look the same and cost next to nothing.
    func scrollEdgeFade(over ground: Color) -> some View {
        modifier(ScrollEdgeFadeStrips(ground: ground))
    }
}

struct ScrollEdgeFadeStrips: ViewModifier {
    let ground: Color
    @State private var edges = ScrollEdgeFadeMask.Edges()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            // The insets change with every step of a large title that folds away, so only the strips themselves animate.
            .onScrollGeometryChange(for: ScrollEdgeFadeMask.Edges.self, of: ScrollEdgeFadeMask.edges) { _, next in edges = next }
            .overlay {
                Color.clear
                    .overlay(alignment: .top) { strip(edges.insets.top, shows: edges.top) }
                    .overlay(alignment: .bottom) { strip(edges.insets.bottom, shows: edges.bottom).scaleEffect(y: -1) }
                    .ignoresSafeArea()
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
    }

    /// The ground over the hidden inset, then less and less of it.
    private func strip(_ inset: CGFloat, shows: Bool) -> some View {
        VStack(spacing: 0) {
            ground.frame(height: max(inset, 0))
            LinearGradient(colors: [ground, ground.opacity(0)], startPoint: .top, endPoint: .bottom).frame(height: ScrollEdgeFadeMask.depth)
        }
        .opacity(shows ? 1 : 0)
        .animation(reduceMotion ? nil : .easeOut(duration: 0.18), value: shows)
    }
}

struct ScrollEdgeFadeMask: ViewModifier {
    static let depth: CGFloat = 20

    struct Edges: Equatable {
        var top = false, bottom = false, leading = false, trailing = false
        var insets = EdgeInsets()
    }

    @State private var edges = Edges()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: Edges.self, of: Self.edges) { _, next in
                withAnimation(reduceMotion ? nil : .easeOut(duration: 0.18)) { edges = next }
            }
            .mask { shape(edges).ignoresSafeArea() }
    }

    /// What stays in sight. `Color.clear` takes the size it is offered, and the bands lie over it. The bands alone are
    /// at least as tall as both insets, more than the space between them while the keyboard is open. SwiftUI then
    /// centers them there, which lifts the hidden part off the keyboard and leaves an empty band above it.
    func shape(_ edges: Edges) -> some View {
        Color.clear.overlay {
            band(lead: edges.top, trail: edges.bottom, leadInset: edges.insets.top, trailInset: edges.insets.bottom, vertical: true)
                .mask {
                    band(lead: edges.leading, trail: edges.trailing, leadInset: edges.insets.leading,
                         trailInset: edges.insets.trailing, vertical: false)
                }
        }
    }

    static func edges(_ g: ScrollGeometry) -> Edges {
        let v = g.visibleRect, c = g.contentSize, i = g.contentInsets, slack: CGFloat = 0.5
        return Edges(top: v.minY > -i.top + slack, bottom: v.maxY < c.height + i.bottom - slack,
                     leading: v.minX > -i.leading + slack, trailing: v.maxX < c.width + i.trailing - slack, insets: i)
    }

    /// Hidden inset, fade, full, fade, hidden inset along one axis; a side without more content stays solid.
    private func band(lead: Bool, trail: Bool, leadInset: CGFloat, trailInset: CGFloat, vertical: Bool) -> some View {
        let layout = vertical ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
        let start = Color.black.opacity(lead ? 0 : 1), end = Color.black.opacity(trail ? 0 : 1)
        return layout {
            start.frame(width: vertical ? nil : leadInset, height: vertical ? leadInset : nil)
            LinearGradient(colors: [start, .black], startPoint: vertical ? .top : .leading, endPoint: vertical ? .bottom : .trailing)
                .frame(width: vertical ? nil : Self.depth, height: vertical ? Self.depth : nil)
            Color.black
            LinearGradient(colors: [.black, end], startPoint: vertical ? .top : .leading, endPoint: vertical ? .bottom : .trailing)
                .frame(width: vertical ? nil : Self.depth, height: vertical ? Self.depth : nil)
            end.frame(width: vertical ? nil : trailInset, height: vertical ? trailInset : nil)
        }
    }
}
