//! The fill under the pointer. It fades in as the pointer comes and out as it leaves, so moving
//! across a list or a row of buttons does not flicker. A press still answers in the same frame:
//! the control sets its own pressed fill.

use crate::{motion, theme};
use gpui_kit::{
    App, InteractiveElement, IntoElement, RenderOnce, Rgba, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

/// The hover fill of the control `id`. Add it as the first child of a `relative()` element: it
/// covers the element, under the content that comes after it, and takes no clicks.
pub fn hover_fill(id: &SharedString, fill: Rgba, radius: f32) -> impl IntoElement + use<> {
    HoverFill {
        id: id.clone(),
        fill,
        radius,
    }
}

#[derive(IntoElement)]
struct HoverFill {
    id: SharedString,
    fill: Rgba,
    radius: f32,
}

impl RenderOnce for HoverFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (at, follow) = motion::hover(&self.id, window, cx);
        let area = div()
            .id(SharedString::from(format!("{}.hover.fill", self.id)))
            .absolute()
            .inset_0()
            .rounded(px(self.radius))
            .on_hover(follow);
        if at > 0.0 {
            area.bg(theme::faded(self.fill, at))
        } else {
            area
        }
    }
}
