//! The frame every sheet shares, drawn over the window like a macOS sheet: the scrim, and the
//! card with its title at the top, its groups in the middle, and its buttons at the bottom. The
//! card is at most 90% of the window tall. When the groups need more room, they scroll between
//! the title and the buttons, which stay in place.

use crate::motion;
use crate::theme::{self, Palette, radius, space};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::{
    AnyElement, App, Bounds, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Point, Role, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Window, canvas, div, px, relative,
};
use std::cell::Cell;

/// The most of the window height a sheet takes.
const SHEET_MAX_HEIGHT: f32 = 0.9;

/// What one sheet shows. `id` names the card, `scrim` the scrim around it, and the middle part
/// is `<id>.scroll`.
pub struct Sheet {
    pub id: SharedString,
    pub scrim: SharedString,
    pub label: SharedString,
    pub header: AnyElement,
    pub body: Vec<AnyElement>,
    pub footer: AnyElement,
    /// The middle part's scroll place, from [`super::scroll_handle`].
    pub scroll: ScrollHandle,
}

/// The scrim with the sheet in its center. `arrival` runs from 0 to 1 as the sheet comes in: the
/// scrim fades in, and the sheet fades in and rises a few pixels into place. `trap` keeps Tab
/// inside the sheet.
pub fn sheet(
    palette: Palette,
    sheet: Sheet,
    trap: &FocusHandle,
    arrival: f32,
    on_key: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    // Test launches only: a background screenshot cannot scroll, so the sheet shows its end.
    if std::env::var_os("HUSHPEN_TEST_SHEET_END").is_some() {
        sheet.scroll.scroll_to_bottom();
    }
    let scroll = div()
        .id(SharedString::from(format!("{}.scroll", sheet.id)))
        .test_support()
        .flex_shrink(1.0)
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&sheet.scroll)
        // One wrapper, so the groups keep their height and the wrapper overflows instead.
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::LG))
                .children(sheet.body),
        )
        .child(super::edge_fade(&sheet.scroll, palette.content));
    let card = div()
        .id(sheet.id)
        .test_support()
        .role(Role::Dialog)
        .aria_label(sheet.label)
        .on_key_down(on_key)
        .flex()
        .flex_col()
        .gap(px(space::LG))
        .w(px(space::SHEET_WIDTH))
        .max_h(relative(SHEET_MAX_HEIGHT))
        .p(px(space::XL))
        .bg(palette.content)
        .rounded(px(radius::WINDOW))
        .border(theme::hairline())
        .border_color(palette.sheet_edge)
        .relative()
        .child(
            // The whole card, with its hairline.
            canvas(
                move |bounds, _, _| {
                    let origin = bounds.origin - SCRIM.get();
                    LAST.set(Some((Bounds { origin, ..bounds }, arrival)));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset(-theme::hairline()),
        )
        .child(div().flex_none().child(sheet.header))
        .child(scroll)
        .child(div().flex_none().child(sheet.footer));
    // The trap takes over the id of the element it wraps, so it goes on the scrim and the sheet
    // keeps its own.
    div()
        .focus_trap(sheet.scrim, trap)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme::faded(palette.scrim, arrival))
        .child(
            canvas(|bounds, _, _| SCRIM.set(bounds.origin), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .child(motion::arrive(card, arrival, motion::TRAVEL))
        .into_any_element()
}

thread_local! {
    /// Where the open sheet's scrim starts in the window: not at 0 inside a drawn Linux frame.
    static SCRIM: Cell<Point<Pixels>> = const { Cell::new(Point {
        x: Pixels::ZERO,
        y: Pixels::ZERO,
    }) };
    /// Where the open sheet's card was last drawn on its scrim and how far it had come in, so a
    /// closed one fades out from that place and that strength.
    static LAST: Cell<Option<(Bounds<Pixels>, f32)>> = const { Cell::new(None) };
}

/// What a sheet leaves behind as it closes: the scrim and the blank card fade out together.
/// `open` says whether a sheet shows in this frame. The closed sheet is already gone, so this
/// takes no clicks and no focus: the next click goes to the view under it.
pub fn sheet_leaving(open: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let gone = motion::change("sheet.leaving", open, motion::SLIDE, window, cx);
    if open || gone >= 1.0 {
        return None;
    }
    let palette = theme::palette(cx);
    let (card, arrival) = LAST.get()?;
    Some(
        div()
            .absolute()
            .inset_0()
            .bg(theme::faded(palette.scrim, arrival * (1.0 - gone)))
            .child(
                div()
                    .id("sheet.left")
                    .test_support()
                    .absolute()
                    .left(card.origin.x)
                    .top(card.origin.y + px(motion::NUDGE * gone))
                    .w(card.size.width)
                    .h(card.size.height)
                    .bg(palette.content)
                    .rounded(px(radius::WINDOW))
                    .opacity(motion::fade(arrival) * (1.0 - motion::fade(gone))),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Context, Render, ScrollDelta, TestAppContext, point, size,
    };

    /// A sheet with far more rows than a short window holds.
    struct Long;

    impl Render for Long {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let palette = theme::palette(cx);
            let trap = window.focused(cx).unwrap_or_else(|| cx.focus_handle());
            let row = |n: usize| {
                div()
                    .id(SharedString::from(format!("row.{n}")))
                    .test_support()
                    .h(px(40.0))
                    .into_any_element()
            };
            let sheet = Sheet {
                id: "sheet".into(),
                scrim: "sheet.scrim".into(),
                label: "Long".into(),
                header: div()
                    .id("title")
                    .test_support()
                    .h(px(30.0))
                    .into_any_element(),
                body: (0..40).map(row).collect(),
                footer: div()
                    .id("done")
                    .test_support()
                    .h(px(24.0))
                    .into_any_element(),
                scroll: crate::ui::scroll_handle("sheet.place", window, cx),
            };
            div().size_full().relative().child(super::sheet(
                palette,
                sheet,
                &trap,
                1.0,
                |_, _, _| {},
            ))
        }
    }

    /// A button under a sheet that closes.
    struct Under {
        open: bool,
        clicks: usize,
    }

    impl Render for Under {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .relative()
                .child(
                    div()
                        .id("under")
                        .test_support()
                        .size(px(100.0))
                        .on_click(cx.listener(|under, _, _, _| under.clicks += 1)),
                )
                .children(super::sheet_leaving(self.open, window, cx))
                .children(self.open.then(|| {
                    let sheet = Sheet {
                        id: "sheet".into(),
                        scrim: "sheet.scrim".into(),
                        label: "Short".into(),
                        header: div().h(px(30.0)).into_any_element(),
                        body: Vec::new(),
                        footer: div().h(px(24.0)).into_any_element(),
                        scroll: crate::ui::scroll_handle("sheet.place", window, cx),
                    };
                    let trap = cx.focus_handle();
                    super::sheet(theme::palette(cx), sheet, &trap, 1.0, |_, _, _| {})
                }))
        }
    }

    /// The picture of a closed sheet fades out over the view and never holds back a click.
    #[gpui_kit::test]
    fn a_closed_sheet_fades_out_and_lets_clicks_through(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_global(motion::tests::Play));
        let window = cx.open_window(size(px(600.0), px(500.0)), |_, _| Under {
            open: true,
            clicks: 0,
        });
        let handle: AnyWindowHandle = window.into();
        let draw = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
        };
        let place = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(handle, |_, window, _| {
                window.try_find(id).map(|found| found.bounds())
            })
            .unwrap()
        };
        draw(cx);
        let card = place(cx, "sheet").expect("the open sheet");
        window
            .update(cx, |under, _, cx| {
                under.open = false;
                cx.notify();
            })
            .unwrap();
        draw(cx);
        assert_eq!(place(cx, "sheet"), None);
        let left = place(cx, "sheet.left").expect("its picture");
        assert_eq!(left, card, "the picture starts where the sheet was");
        cx.update_window(handle, |_, window, cx| window.click("under", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(window.read_with(cx, |under, _| under.clicks).unwrap(), 1);
    }

    #[gpui_kit::test]
    fn a_long_sheet_stays_inside_the_window_and_scrolls_between_title_and_buttons(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let handle: AnyWindowHandle = cx
            .open_window(size(px(600.0), px(500.0)), |_, _| Long)
            .into();
        let find = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).expect(id).bounds()
            })
            .unwrap()
        };
        let card = find(cx, "sheet");
        assert!(card.size.height <= px(500.0 * SHEET_MAX_HEIGHT) + px(0.5));
        assert!(card.top() > px(0.0) && card.bottom() < px(500.0));
        let (title, done) = (find(cx, "title"), find(cx, "done"));
        assert!(title.top() >= card.top() && done.bottom() <= card.bottom());
        let first = find(cx, "row.0").top();
        cx.update_window(handle, |_, window, cx| {
            let down = ScrollDelta::Pixels(point(px(0.0), px(-200.0)));
            window.scroll("sheet.scroll", down, cx)
        })
        .unwrap();
        cx.run_until_parked();
        assert!(find(cx, "row.0").top() < first, "the rows scroll");
        assert_eq!(find(cx, "title"), title, "the title stays");
        assert_eq!(find(cx, "done"), done, "the buttons stay");
    }
}
