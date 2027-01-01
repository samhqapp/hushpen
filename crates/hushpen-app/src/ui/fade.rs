//! The more-content edges every scroll area shares: while more content sits past the top or the
//! bottom, the content fades into the surface behind it over the last 20 px. Paint only: it moves
//! no layout and takes no clicks.

use crate::theme::radius;
use gpui_kit::{
    App, Bounds, Corners, ElementId, Hsla, IntoElement, ScrollHandle, Styled, Window, canvas, fill,
    linear_color_stop, linear_gradient, point, px, size,
};

/// How deep the fade reaches into the scroll area.
pub const FADE_DEPTH: f32 = 20.0;

/// A scroll handle that lives as long as the place `id` keeps rendering, for scroll areas with
/// no owner to keep one.
pub fn scroll_handle(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> ScrollHandle {
    window
        .use_keyed_state(id, cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone()
}

/// The fade for the scroll area that tracks `handle`, drawn over `surface`. Add it as the last
/// child of that scroll area: it paints at the area's own edges, wherever the content has scrolled.
pub fn edge_fade(handle: &ScrollHandle, surface: impl Into<Hsla>) -> impl IntoElement {
    fade(handle, surface, 0.0)
}

/// An [`edge_fade`] for a scroll area that fills a card or ends at its bottom, so the fade stays
/// inside the round corners of the card.
pub fn card_fade(handle: &ScrollHandle, surface: impl Into<Hsla>) -> impl IntoElement {
    fade(handle, surface, radius::GROUP)
}

fn fade(handle: &ScrollHandle, surface: impl Into<Hsla>, round: f32) -> impl IntoElement {
    let handle = handle.clone();
    let solid: Hsla = surface.into();
    let clear = Hsla { a: 0.0, ..solid };
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let area = handle.bounds();
            let (offset, max) = (handle.offset().y, handle.max_offset().y);
            let depth = px(FADE_DEPTH).min(area.size.height / 2.0);
            let slack = px(0.5);
            // A head that stays at the top is whole, and fades the rows under it itself.
            let covered = super::pinned::covers(area.top());
            if offset < -slack && !covered {
                let band = Bounds::new(area.origin, size(area.size.width, depth));
                window.paint_quad(
                    fill(
                        band,
                        linear_gradient(
                            180.0,
                            linear_color_stop(solid, 0.0),
                            linear_color_stop(clear, 1.0),
                        ),
                    )
                    .corner_radii(Corners {
                        top_left: px(round),
                        top_right: px(round),
                        ..Corners::default()
                    }),
                );
            }
            if offset > -max + slack {
                let band = Bounds::new(
                    point(area.origin.x, area.bottom() - depth),
                    size(area.size.width, depth),
                );
                let shade = linear_gradient(
                    0.0,
                    linear_color_stop(solid, 0.0),
                    linear_color_stop(clear, 1.0),
                );
                window.paint_quad(fill(band, shade).corner_radii(Corners {
                    bottom_left: px(round),
                    bottom_right: px(round),
                    ..Corners::default()
                }));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
}
