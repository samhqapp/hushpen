//! The fill under the pointer. It fades in as the pointer comes and out as it leaves, so moving
//! across a list or a row of buttons does not flicker. A press still answers in the same frame:
//! the control sets its own pressed fill.

use crate::motion;
use crate::theme::{self, Palette, radius, size, space};
use gpui_kit::{
    App, FocusHandle, InteractiveElement, IntoElement, RenderOnce, Rgba, SharedString,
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

/// How far the fill of a list row reaches past the text and the controls of the row.
pub const ROW_REACH: f32 = space::SM;

/// The fill of the list row `id` under the pointer, under a press, and with the keyboard focus on
/// it. It covers the whole row but keeps off the edge of its card, so the round corners of the
/// card stay clean at the last row. Add it as [`hover_fill`].
pub fn row_fill(
    id: &SharedString,
    palette: Palette,
    focus: Option<&FocusHandle>,
) -> impl IntoElement + use<> {
    RowFill {
        id: id.clone(),
        palette,
        focus: focus.cloned(),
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

#[derive(IntoElement)]
struct RowFill {
    id: SharedString,
    palette: Palette,
    focus: Option<FocusHandle>,
}

impl RenderOnce for RowFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        let (at, follow) = motion::hover(&self.id, window, cx);
        let focused = window.last_input_was_keyboard()
            && self.focus.is_some_and(|focus| focus.is_focused(window));
        let at = if focused { 1.0 } else { at };
        let area = div()
            .id(SharedString::from(format!("{}.hover.fill", self.id)))
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(size::ROW_PADDING - ROW_REACH))
            .right(px(size::ROW_PADDING - ROW_REACH))
            .rounded(px(radius::SELECTION))
            .on_hover(follow)
            .active(move |style| style.bg(palette.selection));
        if at > 0.0 {
            area.bg(theme::faded(palette.hover(), at))
        } else {
            area
        }
    }
}
