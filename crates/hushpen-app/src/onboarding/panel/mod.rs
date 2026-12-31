//! The onboarding page: a step header, one grouped panel for the step, and the Continue button.
//! Continue waits until the step is done. Skip leaves one step, and the quiet button at the top
//! right leaves the whole setup.

mod mic_test;
mod model;
pub(crate) mod permissions;
mod practice;
mod updates;

use super::{Mode, Onboarding};
use crate::theme::{self, BODY, Palette, SECONDARY, StyledType, TITLE, size, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use hushpen_core::onboarding::Step;

/// The page of the current step. A new step fades in and rises into place, as a view does.
pub fn render(
    onboarding: &Entity<Onboarding>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let palette = theme::palette(cx);
    let (step, mode, can_continue, notice) = {
        let me = onboarding.read(cx);
        (
            me.step(),
            me.mode(),
            me.can_continue(cx),
            me.notice().map(str::to_owned),
        )
    };
    let arrival = motion::change(
        hook::id("onboarding", "step"),
        (step, mode),
        motion::BASE,
        window,
        cx,
    );
    let continue_focus = onboarding.read(cx).continue_focus.clone();
    let back_focus = onboarding.read(cx).back_focus.clone();
    let skip_focus = onboarding.read(cx).skip_focus.clone();
    let skip_all_focus = onboarding.read(cx).skip_all_focus.clone();
    let can_skip = onboarding.read(cx).can_skip(cx);
    let skip = {
        let onboarding = onboarding.clone();
        move |_: &mut Window, cx: &mut App| onboarding.update(cx, |me, cx| me.skip(cx))
    };
    let skip_all = {
        let onboarding = onboarding.clone();
        move |_: &mut Window, cx: &mut App| onboarding.update(cx, |me, cx| me.skip_all(cx))
    };
    let can_go_back = onboarding.read(cx).previous(cx).is_some();
    let back = {
        let onboarding = onboarding.clone();
        move |_: &mut Window, cx: &mut App| onboarding.update(cx, |me, cx| me.back(cx))
    };
    let body = match step {
        Step::Permissions => permissions::view(palette, onboarding, cx).into_any_element(),
        Step::MicTest => mic_test::view(palette, onboarding, cx).into_any_element(),
        Step::Model => model::view(palette, onboarding, cx).into_any_element(),
        Step::Practice => practice::view(palette, onboarding, cx).into_any_element(),
        Step::Updates => updates::view(palette, onboarding, cx).into_any_element(),
    };
    let last = step == Step::Updates && mode == Mode::Setup;
    let label = if last { "Finish" } else { "Continue" };
    let advance = {
        let onboarding = onboarding.clone();
        move |_: &mut Window, cx: &mut App| {
            onboarding.update(cx, |me, cx| {
                // A refused Continue has nothing to say: the disabled button already did.
                let _ = me.advance(cx);
            });
        }
    };
    let page = div()
        .id(hook::id("onboarding", "page"))
        .test_support()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w(px(space::ONBOARDING_WIDTH))
        .max_w_full()
        .mx_auto()
        .pt(px(space::SM))
        .pb(px(space::XXL))
        .gap(px(space::LG))
        .child(header(palette, step, mode))
        .child(body)
        .children(notice.map(|message| {
            ui::group(
                hook::id("onboarding", "notice.group"),
                palette,
                vec![ui::notice_row(
                    palette,
                    hook::id("onboarding", "notice"),
                    message,
                    Notice::Alert,
                    None,
                )],
            )
        }))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(space::SM))
                .children((!can_continue).then(|| {
                    let text = first(step);
                    ui::secondary(palette)
                        .id(hook::id("onboarding", "first"))
                        .test_support()
                        .aria_label(text)
                        .flex_1()
                        .min_w_0()
                        .child(text)
                }))
                .children((mode == Mode::Setup && step != Step::Permissions).then(|| {
                    ui::button(
                        palette,
                        hook::id("onboarding", "back"),
                        "Back",
                        Kind::Plain,
                        Some(&back_focus),
                        can_go_back,
                        back,
                    )
                }))
                .children(can_skip.then(|| {
                    ui::button(
                        palette,
                        hook::id("onboarding", "skip"),
                        "Skip",
                        Kind::Plain,
                        Some(&skip_focus),
                        true,
                        skip,
                    )
                }))
                .child(ui::button(
                    palette,
                    hook::id("onboarding", "continue"),
                    label,
                    Kind::Default,
                    Some(&continue_focus),
                    can_continue,
                    advance,
                )),
        )
        // Last in the page, so Tab reaches the step first. It sits on the line of "Step 1 of 5",
        // and its label ends at the edge of the panels.
        .child(
            div()
                .absolute()
                .top(px(space::SM
                    - (size::BUTTON_HEIGHT
                        - SECONDARY.size * SECONDARY.line_height)
                        / 2.0))
                .right(px(-size::BUTTON_PADDING))
                .child(ui::faint_button(
                    palette,
                    hook::id("onboarding", "skip-all"),
                    if mode == Mode::Repair {
                        "Skip"
                    } else {
                        "Skip Setup"
                    },
                    &skip_all_focus,
                    skip_all,
                )),
        );
    motion::arrive(page, arrival, motion::TRAVEL)
}

/// What Continue waits for.
fn first(step: Step) -> &'static str {
    match step {
        Step::Permissions => "To continue, every item above must be ready.",
        Step::MicTest => "To continue, press Test and speak.",
        Step::Model => "To continue, download a speech model.",
        Step::Practice => "To continue, dictate a few words.",
        Step::Updates => "",
    }
}

fn header(palette: Palette, step: Step, mode: Mode) -> impl IntoElement + use<> {
    let (eyebrow, title, detail) = if mode == Mode::Repair {
        (
            "Permissions changed".to_owned(),
            "Permissions".to_owned(),
            "Your system no longer lets Hushpen use something it could use before. Allow it again \
             to continue."
                .to_owned(),
        )
    } else {
        (
            format!("Step {} of {}", step.index() + 1, Step::ALL.len()),
            step.title().to_owned(),
            step_detail(step).to_owned(),
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(hook::id("onboarding", "progress"))
                .test_support()
                .aria_label(eyebrow.clone())
                .text_token(SECONDARY)
                .text_color(palette.label_secondary)
                .child(eyebrow),
        )
        .child(
            div()
                .id(hook::id("onboarding", "title"))
                .test_support()
                .aria_label(title.clone())
                .text_token(TITLE)
                .text_color(palette.label)
                .child(title),
        )
        .child(
            div()
                .id(hook::id("onboarding", "detail"))
                .test_support()
                .text_token(BODY)
                .text_color(palette.label_secondary)
                .child(detail),
        )
}

fn step_detail(step: Step) -> &'static str {
    match step {
        Step::Permissions => "What Hushpen needs from this computer, and if it works now.",
        Step::MicTest => {
            "Press Test, say a sentence, then press Stop. The bars move while you speak."
        }
        Step::Model => {
            "Hushpen turns speech into text on this computer with one model file, checked before use."
        }
        Step::Practice => {
            "Try your dictation shortcut here. After this step the shortcuts work in other apps, too."
        }
        Step::Updates => {
            "Choose if Hushpen may look for new versions. You can change this later in Settings."
        }
    }
}
