//! A head that stays in sight while the list under it scrolls, such as the column names of a
//! table in Models. It stops at the top edge of the scroll area, and leaves with the last row.

use gpui_kit::gpui::{InspectorElementId, Position, Style, relative};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    Window, point, px,
};
use std::cell::Cell;
use std::panic::Location;

thread_local! {
    /// The head that covers the top of a scroll area in this frame: the top edge of the area, and
    /// the height of the head.
    static COVER: Cell<Option<(Pixels, Pixels)>> = const { Cell::new(None) };
}

/// `head`, `height` pixels high, kept in sight over a list. Add it as the last child of the
/// relative box that holds the list, and leave `height` free at the top of the list.
pub fn pinned(height: f32, head: impl IntoElement) -> impl IntoElement {
    Pinned {
        head: head.into_any_element(),
        height: px(height),
    }
}

/// The height a pinned head takes at `top`, the top edge of a scroll area. It is asked once for
/// each frame, by the fade of that area.
pub(super) fn cover_at(top: Pixels) -> Pixels {
    match COVER.get() {
        Some((edge, height)) if (edge - top).abs() < px(0.5) => {
            COVER.set(None);
            height
        }
        _ => Pixels::ZERO,
    }
}

/// How far the head moves down from the top of its list, for a list from `top` to `bottom` in an
/// area that starts at `edge`.
fn drop_by(top: Pixels, bottom: Pixels, edge: Pixels, height: Pixels) -> Pixels {
    let room = (bottom - top - height).max(Pixels::ZERO);
    (edge - top).max(Pixels::ZERO).min(room)
}

struct Pinned {
    head: AnyElement,
    height: Pixels,
}

impl IntoElement for Pinned {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Pinned {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let head = self.head.request_layout(window, cx);
        let mut style = Style {
            position: Position::Absolute,
            ..Style::default()
        };
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        style.inset.top = px(0.0).into();
        style.inset.left = px(0.0).into();
        (window.request_layout(style, [head], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        list: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The mask is what the scroll area shows, so its top is the edge the head stops at.
        let edge = window.content_mask().bounds.top();
        let down = drop_by(list.top(), list.bottom(), edge, self.height);
        if down > Pixels::ZERO && list.bottom() > edge {
            let shown = (list.top() + down + self.height - edge).max(Pixels::ZERO);
            COVER.set(Some((edge, shown)));
        }
        let head = &mut self.head;
        window.with_element_offset(point(Pixels::ZERO, down), |window| {
            head.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.head.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_stops_at_the_edge_and_leaves_with_the_last_row() {
        let drop = |top: f32| f32::from(drop_by(px(top), px(top + 400.0), px(50.0), px(30.0)));
        assert_eq!(drop(80.0), 0.0, "the list starts below the edge");
        assert_eq!(drop(50.0), 0.0);
        assert_eq!(drop(-100.0), 150.0, "it stays at the edge");
        assert_eq!(drop(-340.0), 370.0, "the last row pushes it out");
        assert_eq!(
            f32::from(drop_by(px(0.0), px(20.0), px(50.0), px(30.0))),
            0.0,
            "a list shorter than its head"
        );
    }

    #[test]
    fn the_fade_of_another_area_does_not_take_the_cover() {
        COVER.set(Some((px(50.0), px(30.0))));
        assert_eq!(cover_at(px(120.0)), px(0.0));
        assert_eq!(cover_at(px(50.0)), px(30.0));
        assert_eq!(cover_at(px(50.0)), px(0.0), "once for each frame");
    }
}
