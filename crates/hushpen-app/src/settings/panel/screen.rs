//! The small screen of the Dictation page: a picture of the screen with the dictation bar on it.
//! A click on its top or bottom edge moves the bar there. It works while the bar is off too, and
//! shows the place of the bar as a dashed outline then.

use super::{Page, settings_id};
use crate::motion;
use crate::settings::{Settings, slots};
use crate::theme::{self, Palette, SECONDARY, StyledType, hud, radius, size, space};
use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Rgba, Role, StatefulInteractiveElement, Styled, Toggled, Window,
    div, px, relative, rgb, rgba,
};

const HEIGHT: f32 = 178.0;
/// The picture keeps this width on a narrow page, where its card is as wide as the page.
const NARROW_WIDTH: f32 = 320.0;
const CORNER: f32 = 12.0;
const MENU_BAR: f32 = 10.0;
const EDGE: f32 = 46.0;
const PILL: (f32, f32) = (92.0, 22.0);
/// The top of the pill at the top of the screen, and the way from there to the bottom.
const PILL_TOP: f32 = 16.0;
const PILL_WAY: f32 = HEIGHT - 2.0 * PILL_TOP - PILL.1;
const WAVE: [f32; 10] = [5.0, 8.0, 12.0, 9.0, 14.0, 10.0, 13.0, 7.0, 10.0, 5.0];
/// The lines of text in the window on the screen, as parts of its width.
const TEXT: [f32; 3] = [0.88, 0.96, 0.42];

/// The colors of the picture. It is a drawing of a screen, so they are its own.
struct Paint {
    desk: Rgba,
    menu_bar: Rgba,
    paper: Rgba,
    text: Rgba,
    words: Rgba,
    pill: Rgba,
    pill_edge: Option<Rgba>,
    wave: Rgba,
    ghost: Rgba,
    ghost_edge: Rgba,
}

impl Paint {
    fn of(palette: Palette) -> Self {
        if palette.appearance.is_dark() {
            Self {
                desk: rgba(0x3A414CFF),
                menu_bar: rgba(0x555B65FF),
                paper: rgba(0x1C1E22FF),
                text: rgba(0x3A3D44FF),
                words: rgba(0xB4BCC8FF),
                pill: rgb(hud::color::DARK_SURFACE),
                pill_edge: Some(rgb(hud::color::DARK_EDGE)),
                wave: rgba(0xEEEEEEFF),
                ghost: rgba(0xFFFFFF14),
                ghost_edge: rgba(0x8A94A3FF),
            }
        } else {
            Self {
                desk: rgba(0xD9E0EAFF),
                menu_bar: rgba(0xF5F7FAFF),
                paper: rgba(0xFFFFFFFF),
                text: rgba(0xE3E4E8FF),
                words: rgba(0x4B5463FF),
                pill: rgba(0x1F1F1FFF),
                pill_edge: None,
                wave: rgba(0xEEEEEEFF),
                ghost: rgba(0xFFFFFF59),
                ghost_edge: rgba(0x5C6675FF),
            }
        }
    }
}

pub(super) fn screen(page: &Page, cx: &App) -> AnyElement {
    let me = page.settings.read(cx);
    Screen {
        palette: page.palette,
        settings: page.settings.clone(),
        focus: [
            page.focus[slots::POSITION_TOP].clone(),
            page.focus[slots::POSITION_BOTTOM].clone(),
        ],
        top: me.stored_str("overlay.position") == "top",
        shown: me.stored_bool("overlay.enabled"),
        wide: page.wide,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Screen {
    palette: Palette,
    settings: Entity<Settings>,
    /// The top edge, then the bottom one.
    focus: [FocusHandle; 2],
    top: bool,
    shown: bool,
    /// The page has two columns, so the picture is as wide as its card.
    wide: bool,
}

impl RenderOnce for Screen {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let paint = Paint::of(self.palette);
        let target = if self.top { 0.0 } else { 1.0 };
        let way = motion::toward(
            settings_id("flowbar.position.way"),
            target,
            motion::CALM,
            window,
            cx,
        );
        let [top_focus, bottom_focus] = &self.focus;
        let screen = div()
            .id(settings_id("flowbar.position"))
            .test_support()
            .role(Role::RadioGroup)
            .aria_label("Place of the dictation bar")
            .relative()
            .flex_none()
            .h(px(HEIGHT))
            .mt(px(space::XS))
            .mb(px(space::SM + space::XXS))
            .mx(px(size::ROW_PADDING))
            // Nothing clips to a round corner, so each part that touches one is round itself.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(2.0 * CORNER))
                    .rounded_t(px(CORNER))
                    .bg(paint.menu_bar),
            )
            .child(
                div()
                    .absolute()
                    .top(px(MENU_BAR))
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .rounded_b(px(CORNER))
                    .bg(paint.desk),
            )
            .child(document(self.palette, &paint))
            .child(self.edge(&paint, "top", self.top, top_focus, window, cx))
            .child(self.edge(&paint, "bottom", !self.top, bottom_focus, window, cx))
            .child(pill(&paint, self.shown, PILL_TOP + PILL_WAY * way));
        if self.wide {
            screen
        } else {
            screen.w(px(NARROW_WIDTH))
        }
    }
}

impl Screen {
    /// One edge of the screen. A click on the edge the bar is at puts a bar that was dragged
    /// away back there.
    fn edge(
        &self,
        paint: &Paint,
        key: &'static str,
        chosen: bool,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let id = settings_id(&format!("flowbar.position.{key}"));
        let (at, follow) = motion::pointed(&id, Some(focus), motion::FAST, window, cx);
        let label = if key == "top" {
            "Top of the screen"
        } else {
            "Bottom of the screen"
        };
        let settings = self.settings.clone();
        let edge = div()
            .id(id)
            .test_support()
            .role(Role::RadioButton)
            .aria_label(label)
            .aria_toggled(if chosen {
                Toggled::True
            } else {
                Toggled::False
            })
            .track_focus(focus)
            .absolute()
            .left_0()
            .right_0()
            .h(px(EDGE))
            .flex()
            .justify_center()
            .cursor_pointer()
            .text_token(SECONDARY)
            .text_color(paint.words)
            .on_hover(follow)
            .on_click(move |_: &ClickEvent, _, cx| {
                settings.update(cx, |me, cx| me.set_position(key, cx))
            });
        let edge = if key == "top" {
            edge.top_0().rounded_t(px(CORNER)).pt(px(19.0))
        } else {
            edge.bottom_0().rounded_b(px(CORNER)).pt(px(14.0))
        };
        let edge = if at > 0.0 {
            edge.bg(theme::faded(self.palette.control, at))
        } else {
            edge
        };
        // The bar itself is at the chosen edge.
        if chosen { edge } else { edge.child(label) }
    }
}

/// The window behind the bar, with a few lines of text and the caret where the words go.
fn document(palette: Palette, paint: &Paint) -> Div {
    let line = |part: f32| {
        div()
            .w(relative(part))
            .h(px(5.0))
            .rounded(px(3.0))
            .bg(paint.text)
    };
    let caret = div()
        .flex_none()
        .w(px(1.5))
        .h(px(13.0))
        .bg(palette.accent_mark);
    div()
        .absolute()
        .top(px(48.0))
        .bottom(px(44.0))
        .left(relative(0.15))
        .right(relative(0.15))
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .px(px(space::MD + space::XXS))
        .py(px(space::MD))
        .rounded(px(radius::MENU))
        .bg(paint.paper)
        .child(line(TEXT[0]))
        .child(line(TEXT[1]))
        .child(
            div()
                .flex()
                .items_center()
                .h(px(5.0))
                .gap(px(space::XXS))
                .child(line(TEXT[2]))
                .child(caret),
        )
}

/// The dictation bar at `top` on the screen, or its outline while it is off.
fn pill(paint: &Paint, shown: bool, top: f32) -> Div {
    let pill = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XXS))
        .w(px(PILL.0))
        .h(px(PILL.1))
        .rounded(px(radius::FULL));
    let pill = if shown {
        pill.bg(paint.pill)
            .when_some(paint.pill_edge, |pill, edge| {
                pill.border_1().border_color(edge)
            })
            .children(WAVE.map(|high| div().w(px(2.0)).h(px(high)).rounded(px(1.0)).bg(paint.wave)))
    } else {
        pill.bg(paint.ghost)
            .border(px(1.5))
            .border_dashed()
            .border_color(paint.ghost_edge)
    };
    div()
        .absolute()
        .top(px(top))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill)
}
