import SwiftUI

extension View {
    /// Fades scroll content into whatever sits behind it over 20 pt at each edge with more content past it, and is
    /// gone at the end. Apply to a ScrollView or List, before its background. A mask: paint only, no layout or
    /// hit-test change.
    func scrollEdgeFade() -> some View {
        modifier(ScrollEdgeFadeMask())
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
