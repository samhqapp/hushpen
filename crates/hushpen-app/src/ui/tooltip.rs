//! Tooltips, and the rule that none shows over a sheet. GPUI keeps a tooltip up while the
//! pointer is inside the bounds of its element, even when a sheet covers that element, and a
//! tooltip whose delay started before the sheet opened shows on top of it. The page under a
//! sheet is built inside [`covered`], where [`tooltip`] adds none, and GPUI drops the tooltip of
//! an element that no longer has one.

use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, px,
};
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static COVERED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn is_covered() -> bool {
    COVERED.get()
}

/// Runs `build` with the tooltips of what it builds turned off while `covered`. Only builders
/// that run inside `build` see it, so a view that renders later on its own keeps its tooltips.
pub fn covered<R>(covered: bool, build: impl FnOnce() -> R) -> R {
    let before = COVERED.replace(covered);
    let built = build();
    COVERED.set(before);
    built
}

/// Gives `element` a tooltip that says `text`, unless a sheet covers the page. The text is the
/// label of `tooltip.text`, so a test reads the tooltip that shows.
pub fn tooltip<E: StatefulInteractiveElement>(element: E, text: impl Into<SharedString>) -> E {
    if COVERED.get() {
        return element;
    }
    let text = text.into();
    element.tooltip(move |window, cx| show(text.clone(), window, cx))
}

/// A custom card with the same sheet suppression and entrance as a text tooltip.
pub fn tooltip_card<E: StatefulInteractiveElement, V: Render>(
    element: E,
    build: impl Fn() -> V + 'static,
) -> E {
    if COVERED.get() {
        return element;
    }
    element.tooltip(move |_, cx| {
        let card = cx.new(|_| build()).into();
        cx.new(|_| Arrival(card)).into()
    })
}

/// Like [`tooltip`], for an element that cuts `text` to one line: the tooltip shows only while
/// the text is cut, since a text that shows whole needs none. The text is measured in the font
/// the element draws it in, each frame, so a wider window or a shorter text drops the tooltip.
pub fn tooltip_if_cut<E>(element: E, text: impl Into<SharedString>) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    if COVERED.get() {
        return element;
    }
    let text = text.into();
    let cut = Rc::new(Cell::new(false));
    let measure = {
        let (text, cut) = (text.clone(), Rc::clone(&cut));
        canvas(
            move |bounds, window, _| {
                let style = window.text_style();
                let size = style.font_size.to_pixels(window.rem_size());
                let run = style.to_run(text.len());
                let line = window.text_system().shape_line(text, size, &[run], None);
                // Half a point covers rounding between the shaped and the laid out width.
                cut.set(line.width > bounds.size.width + px(0.5));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    };
    element.child(measure).tooltip(move |window, cx| {
        if cut.get() {
            show(text.clone(), window, cx)
        } else {
            cx.new(|_| Nothing).into()
        }
    })
}

fn show(text: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    let tip = Tooltip::element(move |_, _| {
        div()
            .id(hook::id("tooltip", "text"))
            .test_support()
            .aria_label(text.clone())
            .child(text.clone())
    })
    .build(window, cx);
    cx.new(|_| Arrival(tip)).into()
}

/// The tooltip of a text that shows whole: GPUI asks for a view, and this one draws nothing.
struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

/// A tooltip that fades in and rises a few pixels into place when it shows. GPUI builds it once
/// each time it shows, so it plays once and not on every frame it stays up.
struct Arrival(AnyView);

impl Render for Arrival {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = motion::enter("tooltip.arrival", motion::FAST, window, cx);
        // The offset moves a child, so the place GPUI picks for the tooltip at the pointer stays
        // the same.
        div().child(motion::arrive(
            div().child(self.0.clone()),
            progress,
            motion::TRAVEL,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, Pixels, Styled, TestAppContext, px, size};
    use std::time::Duration;

    struct Probe;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(tooltip(
                div().id("probe").test_support().size(px(40.0)),
                "Details",
            ))
        }
    }

    fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle, millis: u64) -> Option<Pixels> {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            // The frames the tooltip asked for, as the display would deliver them.
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            window
                .try_find("tooltip.text")
                .map(|found| found.bounds().top())
        })
        .unwrap()
    }

    struct Cut(&'static str);

    impl Render for Cut {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(tooltip_if_cut(
                div()
                    .id("probe")
                    .test_support()
                    .w(px(80.0))
                    .truncate()
                    .child(self.0),
                self.0,
            ))
        }
    }

    fn shows_after_hover(cx: &mut TestAppContext, text: &'static str) -> bool {
        cx.update(gpui_kit::init);
        let handle: AnyWindowHandle = cx
            .open_window(size(px(300.0), px(200.0)), move |_, _| Cut(text))
            .into();
        cx.update_window(handle, |_, window, cx| window.hover("probe", cx))
            .unwrap();
        frame(cx, handle, 500).is_some()
    }

    #[gpui_kit::test]
    fn a_cut_text_shows_whole_in_its_tooltip(cx: &mut TestAppContext) {
        assert!(shows_after_hover(
            cx,
            "Right Alt twice, or Right Alt and Space together"
        ));
    }

    #[gpui_kit::test]
    fn a_text_that_fits_has_no_tooltip(cx: &mut TestAppContext) {
        assert!(!shows_after_hover(cx, "Fn"));
    }

    #[gpui_kit::test]
    fn a_tooltip_rises_into_place_once_as_it_shows(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_global(motion::tests::Play));
        let handle: AnyWindowHandle = cx
            .open_window(size(px(300.0), px(200.0)), |_, _| Probe)
            .into();
        cx.update_window(handle, |_, window, cx| window.hover("probe", cx))
            .unwrap();
        let shown = frame(cx, handle, 500).expect("the tooltip shows after its delay");
        let settled = frame(cx, handle, motion::FAST.as_millis() as u64).unwrap();
        assert_eq!(
            shown - settled,
            px(motion::TRAVEL),
            "it shows lower and rises into place"
        );
        assert_eq!(
            frame(cx, handle, 1_000),
            Some(settled),
            "it stays in place while it is up"
        );
    }
}
