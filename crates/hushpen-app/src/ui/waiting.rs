//! The breathing wave of the flow bar beside a control that waits, such as Play until the voice
//! makes its first sound. The words beside it say what it waits for.

use crate::flow_bar::view::waiting_wave;
use crate::motion;
use crate::theme::Palette;
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    App, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, div,
};

/// The wave of the wait `id`. It fades in, and it moves until the wait ends.
pub fn waiting(palette: Palette, id: SharedString) -> impl IntoElement {
    Waiting {
        id,
        tone: palette.label_secondary.into(),
    }
}

#[derive(IntoElement)]
struct Waiting {
    id: SharedString,
    tone: Hsla,
}

impl RenderOnce for Waiting {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = motion::enter(self.id.clone(), motion::BASE, window, cx);
        let ms = motion::elapsed(format!("{}.wave", self.id), window, cx);
        div()
            .id(self.id)
            .test_support()
            .flex_none()
            .opacity(shown)
            .child(waiting_wave(ms, self.tone))
    }
}
