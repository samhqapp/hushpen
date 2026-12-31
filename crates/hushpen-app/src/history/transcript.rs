use super::History;
use crate::theme::{self, BODY, Palette, StyledType, radius, size, space};
use crate::{hook, motion, ui};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Rgba, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div, point, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const WIDTH: f32 = 440.0;
const MAX_HEIGHT: f32 = 280.0;
const LEAVE_DELAY: Duration = Duration::from_millis(180);

#[derive(Default)]
pub(super) struct Preview(Option<Open>);

#[derive(Clone)]
struct Open {
    key: SharedString,
    anchor: Bounds<Pixels>,
    surface: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    pinned: bool,
    copied: bool,
}

#[derive(IntoElement)]
pub(super) struct Trigger {
    pub(super) preview: Entity<Preview>,
    pub(super) history: Entity<History>,
    pub(super) key: SharedString,
    pub(super) id: SharedString,
    pub(super) palette: Palette,
    pub(super) display: SharedString,
    pub(super) full: SharedString,
    pub(super) shortened: bool,
    pub(super) element: Div,
    pub(super) interactive: bool,
    pub(super) suppressed: bool,
}

impl RenderOnce for Trigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            preview,
            history,
            key,
            id,
            palette,
            display,
            full,
            shortened,
            element,
            interactive,
            suppressed,
        } = self;
        let element = element.id(id).test_support().aria_label(display.clone());
        if suppressed {
            return element.child(display).into_any_element();
        }
        let (focus, copy_focus, overflow) = window
            .use_keyed_state(hook::id("history.transcript-focus", &key), cx, |_, cx| {
                (
                    cx.focus_handle(),
                    cx.focus_handle().tab_stop(false),
                    Rc::new(Cell::new(false)),
                )
            })
            .read(cx)
            .clone();
        let truncated = overflow.get();
        let focus = focus.tab_stop(truncated);
        let current = preview.read(cx).0.clone().filter(|open| open.key == key);
        let overlay = current.map(|open| {
            popover(
                (&history, &preview),
                open,
                palette,
                (&focus, &copy_focus),
                full.clone(),
                window,
                cx,
            )
        });
        let measured = Rc::new(Cell::new(None));
        let measure = canvas(
            {
                let (measured, preview, key, display) = (
                    measured.clone(),
                    preview.clone(),
                    key.clone(),
                    display.clone(),
                );
                let multiline = full.contains(['\r', '\n']);
                move |bounds, window, cx| {
                    let visible = window.content_mask().bounds.intersects(&bounds);
                    let cut = visible
                        && (shortened || multiline || {
                            let style = window.text_style();
                            let font_size = style.font_size.to_pixels(window.rem_size());
                            let run = style.to_run(display.len());
                            let line =
                                window
                                    .text_system()
                                    .shape_line(display, font_size, &[run], None);
                            line.width > bounds.size.width + px(0.5)
                        });
                    if interactive && overflow.replace(cut) != cut {
                        window.request_animation_frame();
                    }
                    if cut {
                        measured.set(Some(bounds));
                    }
                    if preview.read(cx).0.as_ref().is_some_and(|open| {
                        open.key == key && (!visible || !cut || open.anchor != bounds)
                    }) {
                        let (preview, key) = (preview.clone(), key.clone());
                        window.defer(cx, move |_, cx| dismiss(&preview, &key, cx));
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let activate = {
            let (preview, key) = (preview.clone(), key.clone());
            move |bounds, pinned, window: &mut Window, cx: &mut App| {
                if show(&preview, &key, bounds, pinned, cx) && pinned {
                    window.focus(&copy_focus, cx);
                }
            }
        };
        let on_hover = {
            let (preview, key, measured, activate) = (
                preview.clone(),
                key.clone(),
                measured.clone(),
                activate.clone(),
            );
            move |inside: &bool, window: &mut Window, cx: &mut App| {
                if *inside {
                    if let Some(bounds) = measured.get() {
                        activate(bounds, false, window, cx);
                    }
                } else {
                    leave(&preview, &key, window, cx);
                }
            }
        };
        let on_click = {
            let (measured, activate) = (measured.clone(), activate.clone());
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(bounds) = measured.get() {
                    cx.stop_propagation();
                    activate(bounds, true, window, cx);
                }
            }
        };
        let element = element.on_hover(on_hover);
        let element = if interactive {
            let element = if truncated {
                element.role(Role::Button)
            } else {
                element
            };
            element
                .track_focus(&focus)
                .focus_visible(move |style| style.bg(palette.selection))
                .on_click(on_click)
                .on_key_down(move |event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space")
                        && let Some(bounds) = measured.get()
                    {
                        cx.stop_propagation();
                        activate(bounds, true, window, cx);
                    }
                })
        } else {
            element
        };
        let wrapper = div().min_w_0();
        let wrapper = if interactive {
            wrapper.flex_1()
        } else {
            wrapper
        };
        wrapper
            .child(element.w_full().child(display).child(measure))
            .children(overlay)
            .into_any_element()
    }
}

fn show(
    preview: &Entity<Preview>,
    key: &SharedString,
    anchor: Bounds<Pixels>,
    pinned: bool,
    cx: &mut App,
) -> bool {
    preview.update(cx, |preview, cx| {
        if let Some(open) = &mut preview.0 {
            if open.key == *key {
                if pinned && !open.pinned {
                    open.pinned = true;
                    cx.refresh_windows();
                    return true;
                }
                return false;
            }
            if open.pinned && !pinned {
                return false;
            }
        }
        preview.0 = Some(Open {
            key: key.clone(),
            anchor,
            surface: Rc::new(Cell::new(Bounds::default())),
            scroll: ScrollHandle::new(),
            pinned,
            copied: false,
        });
        cx.refresh_windows();
        true
    })
}

fn dismiss(preview: &Entity<Preview>, key: &SharedString, cx: &mut App) {
    preview.update(cx, |preview, cx| {
        if preview.0.as_ref().is_some_and(|open| open.key == *key) {
            preview.0 = None;
            cx.refresh_windows();
        }
    });
}

fn leave(preview: &Entity<Preview>, key: &SharedString, window: &mut Window, cx: &mut App) {
    let Some(open) = preview.read(cx).0.as_ref() else {
        return;
    };
    if open.key != *key || open.pinned {
        return;
    }
    let (preview, open) = (preview.downgrade(), open.clone());
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            let _ = cx.update(|window, cx| {
                let Some(preview) = preview.upgrade() else {
                    return;
                };
                let mouse = window.mouse_position();
                if preview.read(cx).0.as_ref().is_some_and(|current| {
                    Rc::ptr_eq(&open.surface, &current.surface)
                        && !current.pinned
                        && !current.anchor.contains(&mouse)
                        && !current.surface.get().contains(&mouse)
                }) {
                    dismiss(&preview, &open.key, cx);
                }
            });
        })
        .detach();
}

fn popover(
    (history, preview): (&Entity<History>, &Entity<Preview>),
    open: Open,
    palette: Palette,
    (opener, copy_focus): (&FocusHandle, &FocusHandle),
    full: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let viewport = window.viewport_size();
    let margin = px(space::SM);
    let gap = px(space::XXS);
    let below = viewport.height - open.anchor.bottom() - margin - gap;
    let above = open.anchor.top() - margin - gap;
    let opens_above = below < px(MAX_HEIGHT) && above > below;
    let height = if opens_above { above } else { below }.clamp(px(0.0), px(MAX_HEIGHT));
    let max_width = (viewport.width - margin * 2.0).max(px(0.0));
    let width = px(WIDTH).min(max_width);
    let x = (open.anchor.right() - width).clamp(margin, margin + max_width - width);
    let y = if opens_above {
        open.anchor.top() - gap
    } else {
        open.anchor.bottom() + gap
    };
    let anchor = if opens_above {
        gpui_kit::Anchor::BottomLeft
    } else {
        gpui_kit::Anchor::TopLeft
    };
    let surface = Rgba {
        a: 1.0,
        ..palette.menu
    };
    let label = if open.copied {
        "Copied"
    } else {
        "Copy transcript"
    };
    let press = {
        let (preview, history, key, full) = (
            preview.clone(),
            history.clone(),
            open.key.clone(),
            full.clone(),
        );
        move |cx: &mut App| {
            history.update(cx, |history, cx| {
                history.copy_text(full.to_string(), "copied", cx)
            });
            preview.update(cx, |preview, cx| {
                if let Some(open) = preview.0.as_mut().filter(|open| open.key == key) {
                    open.copied = true;
                    cx.refresh_windows();
                }
            });
        }
    };
    let copy = {
        let click = press.clone();
        ui::tooltip(
            div()
                .id(hook::id("history", "transcript-copy"))
                .test_support()
                .role(Role::Button)
                .aria_label(label)
                .track_focus(copy_focus)
                .focus_visible(move |style| style.bg(palette.selection))
                .relative()
                .child(ui::hover_fill(
                    &hook::id("history", "transcript-copy"),
                    palette.selection,
                    radius::BUTTON,
                ))
                .active(move |style| style.bg(palette.control))
                .cursor_pointer()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(size::BUTTON_HEIGHT))
                .rounded(px(radius::BUTTON))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    click(cx);
                }),
            label,
        )
        .on_key_down(move |event, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                press(cx);
            }
        })
        .child(ui::swap_icon(
            &hook::id("history", "transcript-copy"),
            [IconName::Copy, IconName::Check],
            [palette.label_secondary; 2],
            size::NAV_ICON,
            open.copied,
        ))
    };
    let close_outside = {
        let (preview, key, anchor) = (preview.clone(), open.key.clone(), open.anchor);
        move |event: &gpui_kit::MouseDownEvent, _: &mut Window, cx: &mut App| {
            if !anchor.contains(&event.position) {
                dismiss(&preview, &key, cx);
            }
        }
    };
    let close_on_leave = {
        let (preview, key) = (preview.clone(), open.key.clone());
        move |inside: &bool, window: &mut Window, cx: &mut App| {
            if !*inside {
                leave(&preview, &key, window, cx);
            }
        }
    };
    let handle = window.window_handle();
    window.use_keyed_state(hook::id("history.transcript-escape", &open.key), cx, {
        let (preview, key, opener, copy_focus) = (
            preview.downgrade(),
            open.key.clone(),
            opener.clone(),
            copy_focus.clone(),
        );
        move |_, cx| {
            cx.intercept_keystrokes(move |event, window, cx| {
                if event.keystroke.key == "escape"
                    && window.window_handle() == handle
                    && let Some(preview) = preview.upgrade()
                    && preview
                        .read(cx)
                        .0
                        .as_ref()
                        .is_some_and(|open| open.key == key)
                {
                    if copy_focus.is_focused(window) {
                        window.focus(&opener, cx);
                    }
                    dismiss(&preview, &key, cx);
                    cx.stop_propagation();
                }
            })
        }
    });
    let arrival = motion::enter(
        hook::id("history.transcript-arrival", &open.key),
        motion::FAST,
        window,
        cx,
    );
    let panel_bounds = open.surface;
    let panel = div()
        .id(hook::id("history", "transcript-popover"))
        .test_support()
        .occlude()
        .w(width)
        .flex()
        .items_start()
        .gap(px(space::SM))
        .p(margin)
        .rounded(px(radius::GROUP))
        .border(theme::hairline())
        .border_color(palette.separator)
        .bg(surface)
        .shadow(vec![BoxShadow {
            color: palette.shadow.into(),
            offset: point(px(0.0), px(space::XS)),
            blur_radius: px(space::MD),
            spread_radius: px(0.0),
            inset: false,
        }])
        .on_mouse_down_out(close_outside)
        .on_hover(close_on_leave)
        .child(
            canvas(
                move |bounds, _, _| panel_bounds.set(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .id(hook::id("history", "transcript-scroll"))
                .flex_1()
                .min_w_0()
                .max_h((height - margin * 2.0 - theme::hairline() * 2.0).max(px(0.0)))
                .overflow_y_scroll()
                .track_scroll(&open.scroll)
                .child(
                    div()
                        .id(hook::id("history", "transcript-text"))
                        .test_support()
                        .aria_label(full.clone())
                        .text_token(BODY)
                        .text_color(palette.label)
                        .whitespace_normal()
                        .child(full),
                )
                .child(ui::edge_fade(&open.scroll, surface)),
        )
        .child(copy);
    deferred(
        anchored()
            .anchor(anchor)
            .position(point(x, y))
            .snap_to_window_with_margin(margin)
            .child(panel.opacity(arrival)),
    )
    .into_any_element()
}
