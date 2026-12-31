//! The Example card of the Cleanup page: one spoken sentence and what the chosen profile makes of
//! it. The sentences are fixed, and no model runs for them.

use super::{Page, settings_id};
use crate::ai_cleanup;
use crate::motion;
use crate::theme::{self, BODY, Palette, SECONDARY, StyledType, size, space};
use crate::ui;
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::llm_prompt::Profile;

const SPOKEN: &str = "um so can you send me the the report by friday no wait thursday and uh also \
                      the invoice thanks";
const CLEANUP_OFF: &str =
    "So can you send me the report by Friday no wait Thursday and also the invoice thanks";

/// The sentence as `profile` would write it. A profile of the person starts from General.
fn written(profile: Profile) -> &'static str {
    match profile {
        Profile::Auto => "Could you send me the report by Thursday, and also the invoice? Thanks.",
        Profile::General | Profile::Custom(_) => {
            "Can you send me the report by Thursday, and also the invoice? Thanks."
        }
        Profile::Message => "Can you send me the report by Thursday? And the invoice too, thanks",
        Profile::Email => {
            "Could you please send me the report by Thursday, and also the invoice?\nThanks."
        }
        Profile::Notes => "- Report by Thursday\n- Invoice too",
        Profile::Prompt => "Send me the report by Thursday. Include the invoice.",
        Profile::Research => {
            "Can you send me the report by Thursday, and also the invoice? Thanks."
        }
        Profile::Writing => {
            "So, can you send me the report by Thursday, and also the invoice? Thanks."
        }
    }
}

pub(super) fn example(page: &Page, window: &mut Window, cx: &mut App) -> AnyElement {
    let palette = page.palette;
    let me = page.settings.read(cx);
    let profile = me
        .stored_bool("cleanup.llm.enabled")
        .then(|| me.cleanup_profile());
    let (heading, after) = match profile {
        None => ("After, with AI cleanup off".to_owned(), CLEANUP_OFF),
        Some(profile) => {
            let name = ai_cleanup::profile_label(&me.storage, profile);
            // Auto follows the app, so the example names one.
            let place = if profile == Profile::Auto {
                " in Mail"
            } else {
                ""
            };
            (format!("After, with {name}{place}"), written(profile))
        }
    };
    let shown = motion::change(
        settings_id("cleanup.example.change"),
        heading.clone(),
        motion::CALM,
        window,
        cx,
    );
    let body = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(space::XS))
        .px(px(size::ROW_PADDING))
        .pb(px(space::SM))
        .child(small(palette, "You say".to_owned()))
        .child(
            words(SPOKEN)
                .id(settings_id("cleanup.example.before"))
                .test_support()
                .aria_label(SPOKEN)
                .bg(palette.control)
                .text_color(palette.label_secondary),
        )
        .child(small(palette, heading).mt(px(space::XS)))
        .child(
            words(after)
                .id(settings_id("cleanup.example.after"))
                .test_support()
                .aria_label(after)
                // The longest one takes three lines in a column, so a new pick moves nothing.
                .min_h(px(76.0))
                .bg(theme::faded(palette.accent, 0.08))
                .text_color(theme::faded(palette.label, shown)),
        )
        .into_any_element();
    ui::card(
        settings_id("cleanup.example"),
        palette,
        "Example",
        vec![body],
        None,
    )
}

fn small(palette: Palette, text: String) -> Div {
    div()
        .text_token(SECONDARY)
        .text_color(palette.label_secondary)
        .child(SharedString::from(text))
}

/// A box of words. A new line in them starts a new line.
fn words(text: &'static str) -> Div {
    div()
        .w_full()
        .rounded(px(10.0))
        .px(px(space::MD))
        .py(px(9.0))
        .text_token(BODY)
        .children(text.lines().map(|line| div().child(line)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_keeps_the_facts_and_drops_what_was_taken_back() {
        for profile in Profile::ALL.into_iter().chain([Profile::Custom(1)]) {
            let text = written(profile).to_lowercase();
            assert!(text.contains("thursday"), "{profile:?}");
            assert!(text.contains("invoice"), "{profile:?}");
            assert!(!text.contains("friday"), "{profile:?}");
        }
        assert!(CLEANUP_OFF.contains("Friday no wait Thursday"));
    }
}
