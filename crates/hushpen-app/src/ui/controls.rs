//! The controls of a row: the push button, the switch, the slider, the pop-up button, the text
//! field, and the progress track.

use super::glyph;
use super::scope::Widths;
use crate::theme::{self, BUTTON, Palette, StyledType, radius, size, space};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable, Size};
use gpui_kit::gpui::accesskit::Toggled;
use gpui_kit::{
    App, Bounds, ClickEvent, Div, Element, Entity, FocusHandle, Focusable as _, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels,
    RenderOnce, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
    relative, svg,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The accent fill: the one action of the page or row.
    Default,
    /// A neutral fill.
    Plain,
}

/// A push button, 22 px high. A disabled one keeps its focus handle so focus never falls out of
/// the window when the button turns off under the user's finger.
pub fn button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    kind: Kind,
    focus: Option<&FocusHandle>,
    enabled: bool,
    press: F,
) -> impl IntoElement + use<F> {
    push_button(palette, id, label, None, 0.0, kind, focus, enabled, press)
}

/// A [`button`] with an icon before its label. It is at least `width` wide, so a label that
/// changes, such as Play and Pause, moves nothing beside it.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments of button, its icon and its width"
)]
pub fn wide_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    icon: IconName,
    width: f32,
    kind: Kind,
    focus: Option<&FocusHandle>,
    enabled: bool,
    press: F,
) -> impl IntoElement + use<F> {
    let icon = Some((icon, space::XS + space::XXS));
    push_button(palette, id, label, icon, width, kind, focus, enabled, press)
}

/// A quiet text button with no fill, for an action that must not compete with the page. Hover
/// darkens the text; keyboard focus is the focus fill (D-32).
pub fn faint_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    focus: &FocusHandle,
    press: F,
) -> impl IntoElement + use<F> {
    hook::mark_disabled(&id, false);
    let element = div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .h(px(size::BUTTON_HEIGHT))
        .px(px(size::BUTTON_PADDING))
        .rounded(px(radius::BUTTON))
        .text_token(BUTTON)
        .text_color(palette.label_secondary)
        .track_focus(focus)
        .focus_visible(move |style| style.bg(palette.focus()))
        .cursor_pointer()
        .hover(move |style| style.text_color(palette.label))
        .on_click(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            press(window, cx)
        });
    super::announced(element.child(label), false)
}

/// A plain "Back" button with the chevron of the Settings sidebar's Back row before its label.
pub fn back_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    focus: Option<&FocusHandle>,
    press: F,
) -> impl IntoElement + use<F> {
    back_to(palette, id, "Back", focus, press)
}

/// A [`back_button`] that names the place it goes back to.
pub fn back_to<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    focus: Option<&FocusHandle>,
    press: F,
) -> impl IntoElement + use<F> {
    push_button(
        palette,
        id,
        label,
        Some((IconName::ChevronLeft, space::XXS)),
        0.0,
        Kind::Plain,
        focus,
        true,
        press,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "the arguments of button and its icon"
)]
fn push_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    // The icon before the label, and the space between the two.
    icon: Option<(IconName, f32)>,
    width: f32,
    kind: Kind,
    focus: Option<&FocusHandle>,
    enabled: bool,
    press: F,
) -> impl IntoElement + use<F> {
    hook::mark_disabled(&id, !enabled);
    let (fill, text) = match (kind, enabled) {
        (Kind::Default, true) => (palette.accent, palette.on_accent),
        (Kind::Plain, true) => (palette.control, palette.label),
        (_, false) => (palette.control, palette.label_tertiary),
    };
    // Keyboard focus is a fill, never a ring (D-32): a deeper accent, or the focus fill. A press
    // shows the same fill, in the frame it lands.
    let focused = match kind {
        Kind::Default => theme::faded(palette.accent, 0.7),
        Kind::Plain => palette.focus(),
    };
    let under_pointer = match kind {
        Kind::Default => palette.hover_accent,
        Kind::Plain => palette.hover(),
    };
    let hover = enabled.then(|| super::hover_fill(&id, under_pointer, radius::BUTTON));
    let mut element = div()
        .id(id)
        .relative()
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .h(px(size::BUTTON_HEIGHT))
        .min_w(px(width))
        .px(px(size::BUTTON_PADDING))
        .rounded(px(radius::BUTTON))
        .bg(fill)
        .text_token(BUTTON)
        .text_color(text)
        .children(hover);
    if let Some(focus) = focus {
        element = element
            .track_focus(focus)
            .focus_visible(move |style| style.bg(focused));
    }
    if enabled {
        // A button inside a clickable row (a Transcribe file) must not click the row too.
        let on_click = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            press(window, cx)
        };
        element = element
            .cursor_pointer()
            .active(move |style| style.bg(focused))
            .on_click(on_click);
    }
    /// The icon sits optically inside the padding, so the label keeps its place.
    const ICON_INSET: f32 = 4.0;
    let (gap, inset) = icon.map_or((0.0, 0.0), |(_, gap)| (gap, ICON_INSET));
    let icon = icon.map(|(icon, _)| {
        svg()
            .path(icon.path())
            .size(px(size::QUIET_ICON))
            .flex_none()
            .text_color(text)
    });
    element = element.pl(px(size::BUTTON_PADDING - inset));
    let element = match Widths::here() {
        Some(widths) => {
            let extra = icon.as_ref().map_or(0.0, |_| size::QUIET_ICON + gap);
            let face = div().flex().items_center().justify_center().gap(px(gap));
            let face = face.children(icon).child(label);
            element
                .max_w(px(widths.most()))
                .child(widths.join(label.into(), extra, inset, face))
        }
        None => element.gap(px(gap)).children(icon).child(label),
    };
    super::announced(element, !enabled)
}

/// A button that is one 16 px icon with no fill until hovered, as high as a push button. The
/// tooltip names it; `label` is its name in the accessibility tree.
pub fn icon_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    name: IconName,
    label: String,
    tooltip: &'static str,
    focus: &FocusHandle,
    press: F,
) -> impl IntoElement + use<F> {
    icon_button_enabled(palette, id, name, label, tooltip, focus, true, press)
}

/// An [`icon_button`] that can be off. An off one draws its icon in the tertiary label color and
/// takes no click and no focus; its tooltip still names it.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments of icon_button and its state"
)]
pub fn icon_button_enabled<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    name: IconName,
    label: String,
    tooltip: &'static str,
    focus: &FocusHandle,
    enabled: bool,
    press: F,
) -> impl IntoElement + use<F> {
    let tone = if enabled {
        palette.label_secondary
    } else {
        palette.label_tertiary
    };
    icon_frame(palette, id, label, tooltip, focus, enabled, press).child(
        svg()
            .path(name.path())
            .size(px(size::NAV_ICON))
            .flex_none()
            .text_color(tone),
    )
}

/// An [`icon_button`] for a secondary action, such as Details: its icon is 14 px in the tertiary
/// label color and turns secondary while the pointer is over the 22 px button, so it stays out of
/// the way of the actions beside it.
pub fn quiet_icon_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    name: IconName,
    label: String,
    tooltip: &'static str,
    focus: &FocusHandle,
    press: F,
) -> impl IntoElement + use<F> {
    let hover = palette.label_secondary;
    icon_frame(palette, id, label, tooltip, focus, true, press).child(
        svg()
            .path(name.path())
            .size(px(size::QUIET_ICON))
            .flex_none()
            .text_color(palette.label_tertiary)
            .group_hover(ICON_GROUP, move |style| style.text_color(hover)),
    )
}

/// An icon button for one of two states, such as Play and Pause: it shows `icons[1]` while
/// `on`. A change cross-fades the two icons, the new one growing into place.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments of icon_button and its state"
)]
pub fn swap_icon_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    icons: [IconName; 2],
    on: bool,
    label: &'static str,
    tooltip: &'static str,
    focus: &FocusHandle,
    press: F,
) -> impl IntoElement + use<F> {
    let tones = [palette.label_secondary; 2];
    let swap = swap_icon(
        &id,
        icons.map(|icon| icon.path()),
        tones,
        size::NAV_ICON,
        on,
    );
    icon_frame(palette, id, label.to_owned(), tooltip, focus, true, press).child(swap)
}

/// `icons[1]` while `on`, else `icons[0]`, each in its tone. A change cross-fades the two, the
/// new one growing into place. `id` is the control the icon is in.
pub fn swap_icon(
    id: &SharedString,
    icons: [SharedString; 2],
    tones: [Rgba; 2],
    side: f32,
    on: bool,
) -> impl IntoElement + use<> {
    let place = SharedString::from(format!("{id}.icon"));
    motion::moving(
        place.clone(),
        if on { 1.0 } else { 0.0 },
        motion::FAST,
        move |at| {
            let icons = &icons;
            // A settled frame draws only the icon of the state, as `icon_button` draws it.
            let layer = |index: usize, shown: f32| {
                (shown > 0.0).then(|| {
                    let scale = SWAP_ICON_FROM + (1.0 - SWAP_ICON_FROM) * shown;
                    // A five-tap blur during the crossfade. Settled buttons draw a single glyph.
                    let glyph = move || {
                        svg()
                            .path(icons[index].clone())
                            .size_full()
                            .text_color(tones[index])
                    };
                    let spread = 4.0 * shown * (1.0 - shown);
                    let icon = div()
                        .id(SharedString::from(format!("{place}.{index}")))
                        .test_support()
                        .flex_none()
                        .relative()
                        .size(px(side * scale))
                        .child(glyph().opacity(1.0 - spread * 0.5))
                        .children(
                            [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)]
                                .into_iter()
                                .filter(|_| spread > 0.0)
                                .map(|(x, y)| {
                                    div()
                                        .absolute()
                                        .size_full()
                                        .left(px(x))
                                        .top(px(y))
                                        .opacity(0.125 * spread)
                                        .child(glyph())
                                }),
                        );
                    let icon = if shown < 1.0 {
                        icon.opacity(shown)
                    } else {
                        icon
                    };
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon)
                })
            };
            div()
                .relative()
                .flex_none()
                .size(px(side))
                .children(layer(0, 1.0 - at))
                .children(layer(1, at))
        },
    )
}

/// The scale an icon of a [`swap_icon_button`] grows from as it comes in.
const SWAP_ICON_FROM: f32 = 0.25;

/// The hover group of an icon button, so its icon can change color with the 22 px square.
const ICON_GROUP: &str = "icon-button";

/// The 22 px square of an icon button, with its focus and hover fills, tooltip, and click.
fn icon_frame<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: String,
    tooltip: &'static str,
    focus: &FocusHandle,
    enabled: bool,
    press: F,
) -> impl IntoElement + ParentElement + use<F> {
    hook::mark_disabled(&id, !enabled);
    let hover = enabled.then(|| super::hover_fill(&id, palette.selection, radius::BUTTON));
    let element = div()
        .id(id)
        .relative()
        .children(hover)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .group(ICON_GROUP)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size::BUTTON_HEIGHT))
        .rounded(px(radius::BUTTON));
    let element = super::tooltip(element, tooltip);
    let element = if enabled {
        let on_click = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            press(window, cx)
        };
        element
            .track_focus(focus)
            .focus_visible(move |style| style.bg(palette.focus()))
            .cursor_pointer()
            .active(move |style| style.bg(palette.control))
            .on_click(on_click)
    } else {
        element
    };
    super::announced(element, !enabled)
}

/// The focus fill of a switch or a slider reaches this far outside the track. The control is
/// drawn this far right of its place, so its track ends on the same line as the buttons in the
/// rows around it.
const FOCUS_OUTSET: f32 = space::XS;

/// A switch with its label for the accessibility tree. The whole control, focus fill included,
/// is the element with `id`. The track is the accent while it is on. A change slides the knob
/// across and blends the track into its new fill.
pub fn switch<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    on: bool,
    enabled: bool,
    focus: &FocusHandle,
    toggle: F,
) -> impl IntoElement + use<F> {
    hook::mark_disabled(&id, !enabled);
    let focus = focus.clone();
    let place = SharedString::from(format!("{id}.knob"));
    let target = if on { 1.0 } else { 0.0 };
    motion::moving(place, target, motion::SLIDE, move |at: f32| {
        let knob = div()
            .size(px(size::SWITCH_KNOB))
            .flex_none()
            .rounded(px(radius::FULL))
            .bg(palette.knob);
        let track = div()
            .w(px(size::SWITCH_WIDTH))
            .h(px(size::SWITCH_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .px(px((size::SWITCH_HEIGHT - size::SWITCH_KNOB) / 2.0))
            .rounded(px(radius::FULL));
        // At rest the switch is drawn as it always was. On the way, the accent fades in over the
        // off fill and the knob stands part of the way across.
        let track = if at >= 1.0 {
            track.bg(palette.accent_mark).justify_end().child(knob)
        } else if at <= 0.0 {
            track.bg(palette.switch_off).justify_start().child(knob)
        } else {
            track
                .relative()
                .bg(palette.switch_off)
                .justify_start()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(radius::FULL))
                        .bg(palette.accent_mark)
                        .opacity(at),
                )
                .child(knob.ml(px(at * (size::SWITCH_WIDTH - size::SWITCH_HEIGHT))))
        };
        let mut element = switch_frame(palette, id, label, on, enabled, &focus).child(track);
        if enabled {
            let on_click =
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| toggle(window, cx);
            element.element = element.element.cursor_pointer().on_click(on_click);
        }
        element
    })
}

/// The switch without its track and click: what carries the role, the state, and the focus.
pub(crate) fn switch_frame(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    on: bool,
    enabled: bool,
    focus: &FocusHandle,
) -> super::announced::Announced<
    impl Element + StatefulInteractiveElement + ParentElement + Styled + use<>,
> {
    let mut element = div()
        .id(id)
        .test_support()
        .role(Role::Switch)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .aria_label(format!("{label}, {}", if on { "on" } else { "off" }))
        .flex_none()
        .flex()
        .items_center()
        .p(px(FOCUS_OUTSET))
        .relative()
        .left(px(FOCUS_OUTSET))
        .rounded(px(radius::FULL))
        .opacity(if enabled { 1.0 } else { 0.5 });
    if enabled {
        element = element
            .track_focus(focus)
            .focus_visible(move |style| style.bg(palette.focus()));
    }
    super::announced(element, !enabled)
}

/// How far Left or Right moves a slider: one 5% step.
const SLIDER_STEP: f32 = 0.05;

/// A slider and what its value reads.
pub struct Slider<'a> {
    /// The slider. [`super::slider_row`] puts the reading at `<id>.value` and the row at
    /// `<id>.row`.
    pub id: SharedString,
    /// The title of the row and the name of the slider in the accessibility tree.
    pub label: &'static str,
    /// Where the knob stands, from 0 to 1.
    pub position: f32,
    /// The value in words, such as `150%` or `1.25×`. It is the accessibility value too.
    pub reading: String,
    pub focus: &'a FocusHandle,
}

/// A slider from 0 to 1: the accent fills the track up to a round knob. A press or a drag along
/// it sets the value; Left, Right, Home, and End move it from the keyboard.
pub(super) fn slider<F: Fn(f32, &mut App) + 'static>(
    palette: Palette,
    slider: Slider,
    set: F,
) -> impl IntoElement + use<F> {
    slider_frame(palette, slider, set)
        .flex_none()
        .w(px(super::scope::slider_width() + 2.0 * FOCUS_OUTSET))
}

/// A [`Slider`] as wide as the room beside it, such as the time line of a read.
pub fn wide_slider<F: Fn(f32, &mut App) + 'static>(
    palette: Palette,
    slider: Slider,
    set: F,
) -> impl IntoElement + use<F> {
    slider_frame(palette, slider, set).flex_1().min_w_0()
}

fn slider_frame<F: Fn(f32, &mut App) + 'static>(
    palette: Palette,
    slider: Slider,
    set: F,
) -> impl IntoElement + Styled + use<F> {
    let Slider {
        id,
        label,
        position,
        reading,
        focus,
    } = slider;
    let value = position.clamp(0.0, 1.0);
    let rail = div()
        .relative()
        .flex()
        .items_center()
        .w_full()
        .h(px(size::SWITCH_KNOB))
        .child(
            div()
                .w_full()
                .h(px(size::TRACK_HEIGHT))
                .rounded(px(radius::FULL))
                .bg(palette.track)
                .child(
                    div()
                        .h_full()
                        .w(relative(value))
                        .rounded(px(radius::FULL))
                        .bg(palette.accent_mark),
                ),
        )
        .child(
            // The way of the knob: the rail without the width of the knob.
            div()
                .absolute()
                .top_0()
                .left_0()
                .right(px(size::SWITCH_KNOB))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(relative(value))
                        .size(px(size::SWITCH_KNOB))
                        .rounded(px(radius::FULL))
                        .border_1()
                        .border_color(palette.separator)
                        .bg(palette.knob),
                ),
        );
    // The rail's place on screen, from the frame that drew it, maps a pointer to a value.
    let rail_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let at = {
        let rail_bounds = Rc::clone(&rail_bounds);
        Rc::new(move |x: Pixels| {
            let rail = rail_bounds.get();
            let travel = (f32::from(rail.size.width) - size::SWITCH_KNOB).max(1.0);
            ((f32::from(x - rail.origin.x) - size::SWITCH_KNOB / 2.0) / travel).clamp(0.0, 1.0)
        })
    };
    let set = Rc::new(set);
    div()
        .on_children_prepainted(move |children, _, _| {
            if let Some(rail) = children.first() {
                rail_bounds.set(*rail);
            }
        })
        .id(id)
        .test_support()
        .role(Role::Slider)
        .aria_label(label)
        .aria_value(reading)
        .aria_numeric_value(f64::from(value))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(1.0)
        .track_focus(focus)
        .p(px(FOCUS_OUTSET))
        .relative()
        .left(px(FOCUS_OUTSET))
        .rounded(px(radius::BUTTON))
        .cursor_pointer()
        .focus_visible(move |style| style.bg(palette.focus()))
        .on_mouse_down(MouseButton::Left, {
            let (set, at) = (Rc::clone(&set), Rc::clone(&at));
            move |event: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                set(at(event.position.x), cx)
            }
        })
        .on_mouse_move({
            let set = Rc::clone(&set);
            move |event: &MouseMoveEvent, _: &mut Window, cx: &mut App| {
                if event.pressed_button == Some(MouseButton::Left) {
                    set(at(event.position.x), cx);
                }
            }
        })
        .on_key_down(move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
            let next = match event.keystroke.key.as_str() {
                "left" => value - SLIDER_STEP,
                "right" => value + SLIDER_STEP,
                "home" => 0.0,
                "end" => 1.0,
                _ => return,
            };
            set(next.clamp(0.0, 1.0), cx);
            cx.stop_propagation();
        })
        .child(rail)
}

/// A segmented control: one segment for each `(key, label)` choice on the control fill, the
/// chosen one raised on the segment fill. The control is one tab stop; Left and Right move the
/// choice, and the fill slides to it. Each segment takes `<id>.<key>` and is `width` wide.
#[expect(clippy::too_many_arguments, reason = "the parts of one control")]
pub fn segmented<F: Fn(&'static str, &mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    choices: &[(&'static str, &'static str)],
    width: f32,
    chosen: &str,
    focus: &FocusHandle,
    choose: F,
) -> impl IntoElement + use<F> {
    segments(
        palette,
        id,
        label,
        choices,
        Some(width),
        chosen,
        focus,
        choose,
    )
}

/// A [`segmented`] control as wide as its place, with segments of one width.
pub fn wide_segmented<F: Fn(&'static str, &mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    choices: &[(&'static str, &'static str)],
    chosen: &str,
    focus: &FocusHandle,
    choose: F,
) -> impl IntoElement + use<F> {
    segments(palette, id, label, choices, None, chosen, focus, choose)
}

/// The segments of both kinds. With no `width` they share the width of their place.
#[expect(clippy::too_many_arguments, reason = "the parts of one control")]
fn segments<F: Fn(&'static str, &mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    choices: &[(&'static str, &'static str)],
    width: Option<f32>,
    chosen: &str,
    focus: &FocusHandle,
    choose: F,
) -> impl IntoElement + use<F> {
    let choose = Rc::new(choose);
    let choices = choices.to_vec();
    let keys: Vec<&'static str> = choices.iter().map(|(key, _)| *key).collect();
    let at = keys.iter().position(|key| *key == chosen).unwrap_or(0);
    let focus = focus.clone();
    let place = SharedString::from(format!("{id}.fill"));
    motion::moving(place, at as f32, motion::SLIDE, move |fill: f32| {
        // At rest the chosen segment carries the fill, as it always did. On the way, the fill is a
        // pill of its own under the segments, part of the way across.
        let sliding = fill != at as f32;
        let segments: Vec<_> = choices
            .iter()
            .enumerate()
            .map(|(index, &(key, text))| {
                let selected = index == at;
                let segment_id = SharedString::from(format!("{id}.{key}"));
                let hover = (!selected).then(|| {
                    let radius = radius::BUTTON - space::XXS;
                    super::hover_fill(&segment_id, palette.selection, radius)
                });
                let segment = div()
                    .id(segment_id)
                    .relative()
                    .children(hover)
                    .test_support()
                    .role(Role::Tab)
                    .aria_label(text)
                    .aria_selected(selected)
                    .flex()
                    .items_center()
                    .justify_center()
                    .h_full()
                    .rounded(px(radius::BUTTON - space::XXS))
                    .text_token(BUTTON)
                    .text_color(palette.label)
                    .child(text);
                let segment = match width {
                    Some(width) => segment.w(px(width)),
                    None => segment.flex_1().min_w_0(),
                };
                if selected && !sliding {
                    segment.bg(palette.segment)
                } else if selected {
                    segment
                } else {
                    let choose = Rc::clone(&choose);
                    segment.cursor_pointer().on_click(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            choose(key, window, cx)
                        },
                    )
                }
            })
            .collect();
        let pill = sliding.then(|| {
            let part = 1.0 / segments.len() as f32;
            // Absolute places start at the outer edge, so the pill steps in by the padding.
            div().absolute().inset(px(space::XXS)).child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(fill * part))
                    .w(relative(part))
                    .rounded(px(radius::BUTTON - space::XXS))
                    .bg(palette.segment),
            )
        });
        let frame = match width {
            Some(_) => div().flex_none(),
            None => div().w_full(),
        };
        frame
            .id(id)
            .test_support()
            .role(Role::TabList)
            .aria_label(label)
            .track_focus(&focus)
            .relative()
            .flex()
            .h(px(size::BUTTON_HEIGHT))
            .p(px(space::XXS))
            .rounded(px(radius::BUTTON))
            .bg(palette.control)
            .focus_visible(move |style| style.bg(palette.focus()))
            .on_key_down(
                move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    let next = match event.keystroke.key.as_str() {
                        "left" => at.saturating_sub(1),
                        "right" => at + 1,
                        _ => return,
                    };
                    if let Some(&key) = keys.get(next) {
                        choose(key, window, cx);
                    }
                    cx.stop_propagation();
                },
            )
            .children(pill)
            .children(segments)
    })
}

/// A pop-up button: the current value and a chevron. [`super::pop_up`] adds its menu.
pub(super) fn menu_button<F: Fn(&mut Window, &mut App) + 'static>(
    palette: Palette,
    id: SharedString,
    label: &str,
    current: String,
    enabled: bool,
    focus: &FocusHandle,
    toggle: F,
) -> impl IntoElement + Styled + use<F> {
    hook::mark_disabled(&id, !enabled);
    let hover = enabled.then(|| super::hover_fill(&id, palette.hover(), radius::BUTTON));
    // The pixel test reads the box of the value under this id, to see that its letters fit.
    let value_id = SharedString::from(format!("{id}.current"));
    let mut element = div()
        .id(id)
        .relative()
        .children(hover)
        .test_support()
        .role(Role::Button)
        .aria_label(format!("{label}: {current}"))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .max_w(px(size::POP_UP_MAX_WIDTH))
        .h(px(size::BUTTON_HEIGHT))
        .px(px(size::BUTTON_PADDING))
        .rounded(px(radius::BUTTON))
        .bg(palette.control)
        .text_token(BUTTON)
        .text_color(if enabled {
            palette.label
        } else {
            palette.label_tertiary
        });
    let label = SharedString::from(current);
    let value = div()
        .id(value_id)
        .test_support()
        .min_w_0()
        .truncate_tight()
        .child(label.clone());
    let chevron = glyph(palette, IconName::ChevronDown);
    element = match Widths::here() {
        Some(widths) => {
            let face = div().flex().items_center().justify_between().w_full();
            let face = face.gap(px(space::XS)).child(value).child(chevron);
            element.max_w(px(widths.most())).child(widths.join(
                label,
                space::XS + size::GLYPH,
                0.0,
                face,
            ))
        }
        None => element.child(value).child(chevron),
    };
    if enabled {
        let on_click = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            toggle(window, cx)
        };
        element = element
            .track_focus(focus)
            .cursor_pointer()
            .active(move |style| style.bg(palette.focus()))
            .focus_visible(move |style| style.bg(palette.focus()))
            .on_click(on_click);
    }
    super::announced(element, !enabled)
}

/// A text field on the control fill, as high as a push button so one row of both aligns. It has
/// no stroke; while it has the focus it takes the focus fill. The small kit padding (2 px) leaves
/// the 13 px text 18 px inside the 22 px. A field with text ends with a clear button (×), which
/// empties it and keeps the focus.
pub fn field(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    state: &Entity<InputState>,
) -> Field {
    // Input's own `h` method sets a height that only a multi-line field reads, so the
    // single-line height goes in through the style, where it wins over the size default.
    let mut height = gpui_kit::StyleRefinement::default();
    height.size.height = Some(px(size::BUTTON_HEIGHT).into());
    let input = Input::new(state)
        .id(id)
        .aria_label(label)
        .with_size(Size::Small)
        .refine_style(&height)
        .cleanable(true)
        .rounded(px(radius::BUTTON))
        .border_color(gpui_kit::transparent_black());
    Field {
        input,
        state: state.clone(),
        palette,
    }
}

/// A [`field`]: the kit input, filled by whether it has the focus when it is drawn, since the
/// kit only offers a focus border.
#[derive(IntoElement)]
pub struct Field {
    input: Input,
    state: Entity<InputState>,
    palette: Palette,
}

impl Field {
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.input = self.input.prefix(prefix);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.input = self.input.disabled(disabled);
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        let palette = self.palette;
        self.input.bg(if focused {
            palette.focus()
        } else {
            palette.control
        })
    }
}

/// A [`field`] that leads with the search glyph: the search of a view and of a long menu.
pub fn search_field(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    state: &Entity<InputState>,
) -> Field {
    field(palette, id, label, state).prefix(glyph(palette, IconName::Search))
}

/// A thin bar filled from the left to `fraction` (0 to 1): a download or a play position.
pub fn track(palette: Palette, fraction: f32) -> Div {
    track_in(palette, fraction, palette.label_secondary)
}

/// A [`track`] filled in `tone`.
pub fn track_in(palette: Palette, fraction: f32, tone: Rgba) -> Div {
    div()
        .w_full()
        .h(px(size::TRACK_HEIGHT))
        .rounded(px(radius::FULL))
        .bg(palette.track)
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0.0, 1.0)))
                .rounded(px(radius::FULL))
                .bg(tone),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Context, Render, TestAppContext, WindowHandle, size,
    };

    struct Probe {
        on: bool,
        chosen: &'static str,
        focus: FocusHandle,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let palette = theme::palette(cx);
            div()
                .child(switch(
                    palette,
                    "probe.switch".into(),
                    "Probe",
                    self.on,
                    true,
                    &self.focus,
                    |_, _| {},
                ))
                .child(segmented(
                    palette,
                    "probe.mode".into(),
                    "Mode",
                    &[("a", "A"), ("b", "B")],
                    size::SEGMENT_WIDTH,
                    self.chosen,
                    &self.focus,
                    |_, _, _| {},
                ))
        }
    }

    /// Draws a frame `millis` after the last one, with the frames the last one asked for, and
    /// says how many it asked for.
    fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle, millis: u64) -> usize {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(millis));
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            let asked = window.simulate_next_frame(cx);
            window.render_frame(cx);
            asked
        })
        .unwrap()
    }

    /// A switch and a segmented control slide to a new state, and say the new state at once.
    #[gpui_kit::test]
    fn a_switch_and_a_segmented_control_slide_and_then_rest(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_global(motion::tests::Play));
        let window: WindowHandle<Probe> =
            cx.open_window(size(px(400.0), px(100.0)), |_, cx| Probe {
                on: false,
                chosen: "a",
                focus: cx.focus_handle(),
            });
        let handle: AnyWindowHandle = window.into();
        frame(cx, handle, 0);
        let before = cx
            .update_window(handle, |_, window, _| {
                (
                    window.find("probe.switch").bounds(),
                    window.find("probe.mode.b").bounds(),
                )
            })
            .unwrap();
        window
            .update(cx, |probe, _, cx| {
                probe.on = true;
                probe.chosen = "b";
                cx.notify();
            })
            .unwrap();
        frame(cx, handle, 0);
        let (label, selected, after) = cx
            .update_window(handle, |_, window, _| {
                (
                    window.find("probe.switch").label().map(str::to_owned),
                    window.find("probe.mode.b").selected(),
                    (
                        window.find("probe.switch").bounds(),
                        window.find("probe.mode.b").bounds(),
                    ),
                )
            })
            .unwrap();
        assert_eq!(
            label.as_deref(),
            Some("Probe, on"),
            "the new state reads at once"
        );
        assert_eq!(selected, Some(true));
        assert_eq!(after, before, "only the knob and the fill move");
        assert!(frame(cx, handle, 50) > 0, "the slide asks for frames");
        frame(cx, handle, motion::SLIDE.as_millis() as u64);
        assert_eq!(frame(cx, handle, 0), 0, "at rest it asks for none");
    }

    struct Swap {
        on: bool,
        focus: FocusHandle,
    }

    impl Render for Swap {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let name = if self.on { "Pause" } else { "Play" };
            div().child(swap_icon_button(
                theme::palette(cx),
                "probe.play".into(),
                [IconName::Play, IconName::Pause],
                self.on,
                name,
                name,
                &self.focus,
                |_, _| {},
            ))
        }
    }

    /// Opens a swap button that shows Play, and turns it to Pause.
    fn swap_to_pause(cx: &mut TestAppContext) -> AnyWindowHandle {
        cx.update(gpui_kit::init);
        let window: WindowHandle<Swap> = cx.open_window(size(px(100.0), px(100.0)), |_, cx| Swap {
            on: false,
            focus: cx.focus_handle(),
        });
        let handle: AnyWindowHandle = window.into();
        frame(cx, handle, 0);
        assert_eq!(layers(cx, handle), [Some(ICON), None], "it rests on Play");
        window
            .update(cx, |swap, _, cx| {
                swap.on = true;
                cx.notify();
            })
            .unwrap();
        frame(cx, handle, 0);
        let label = cx
            .update_window(handle, |_, window, _| {
                window.find("probe.play").label().map(str::to_owned)
            })
            .unwrap();
        assert_eq!(
            label.as_deref(),
            Some("Pause"),
            "the new state reads at once"
        );
        handle
    }

    const ICON: f32 = crate::theme::size::NAV_ICON;

    /// The width of the Play and the Pause icon of the swap button, when it draws them.
    fn layers(cx: &mut TestAppContext, handle: AnyWindowHandle) -> [Option<f32>; 2] {
        cx.update_window(handle, |_, window, _| {
            ["probe.play.icon.0", "probe.play.icon.1"].map(|id| {
                window
                    .try_find(id)
                    .map(|icon| f32::from(icon.bounds().size.width))
            })
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn a_swap_icon_button_cross_fades_to_the_icon_of_its_new_state(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(motion::tests::Play));
        let handle = swap_to_pause(cx);
        frame(cx, handle, motion::FAST.as_millis() as u64 / 2);
        let [play, pause] = layers(cx, handle);
        let (play, pause) = (
            play.expect("Play fades out"),
            pause.expect("Pause comes in"),
        );
        assert!(
            0.0 < pause && pause < ICON,
            "Pause grows into place: {pause}"
        );
        assert!(0.0 < play && play < ICON, "Play shrinks away: {play}");
        frame(cx, handle, motion::FAST.as_millis() as u64);
        assert_eq!(layers(cx, handle), [None, Some(ICON)], "it rests on Pause");
        assert_eq!(frame(cx, handle, 0), 0, "at rest it asks for no frames");
    }

    #[gpui_kit::test]
    fn under_reduce_motion_a_swap_icon_button_changes_at_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(motion::tests::Play);
            cx.set_reduce_motion(true);
        });
        let handle = swap_to_pause(cx);
        assert_eq!(layers(cx, handle), [None, Some(ICON)]);
        assert_eq!(frame(cx, handle, 0), 0, "no frame is asked for");
    }
}
