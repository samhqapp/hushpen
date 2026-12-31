//! A head that stays in sight while the list under it scrolls, such as the column names of a
//! table in Models. It stops at the top edge of the scroll area, and leaves with the last row.

use super::fade::FADE_DEPTH;
use gpui_kit::gpui::{InspectorElementId, Position, Style, relative};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, IntoElement, LayoutId,
    Pixels, Window, fill, linear_color_stop, linear_gradient, point, px, size,
};
use std::cell::Cell;
use std::panic::Location;

thread_local! {
    /// The top edge of the scroll area that a head covers in this frame.
    static COVER: Cell<Option<Pixels>> = const { Cell::new(None) };
}

/// `head`, `height` pixels high, kept in sight over a list. While it stays at the edge, the rows
/// fade out under it into `surface`. Add it as the last child of the relative box that holds the
/// list, and leave `height` free at the top of the list.
pub fn pinned(height: f32, surface: impl Into<Hsla>, head: impl IntoElement) -> impl IntoElement {
    Pinned {
        head: head.into_any_element(),
        height: px(height),
        surface: surface.into(),
        fade: None,
    }
}

/// Whether a head covers `top`, the top edge of a scroll area. It is asked once for each frame,
/// by the fade of that area.
pub(super) fn covers(top: Pixels) -> bool {
    let covered = COVER.get().is_some_and(|edge| (edge - top).abs() < px(0.5));
    if covered {
        COVER.set(None);
    }
    covered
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
    surface: Hsla,
    /// Where the rows fade out in this frame.
    fade: Option<Bounds<Pixels>>,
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
            COVER.set(Some(edge));
            let under = list.top() + down + self.height;
            let depth = px(FADE_DEPTH).min(list.bottom() - under);
            self.fade = Some(Bounds::new(
                point(list.left(), under),
                size(list.size.width, depth),
            ));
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
        if let Some(band) = self.fade.take() {
            let clear = Hsla {
                a: 0.0,
                ..self.surface
            };
            window.paint_quad(fill(
                band,
                linear_gradient(
                    180.0,
                    linear_color_stop(self.surface, 0.0),
                    linear_color_stop(clear, 1.0),
                ),
            ));
        }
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
        COVER.set(Some(px(50.0)));
        assert!(!covers(px(120.0)));
        assert!(covers(px(50.0)));
        assert!(!covers(px(50.0)), "once for each frame");
    }
}
