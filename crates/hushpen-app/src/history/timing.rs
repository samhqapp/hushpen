//! The measured stages shared by the list tooltip and the detail facts.
use super::panel::{clip_duration, elapsed_seconds};
use crate::theme::{self, Palette, SECONDARY, StyledType, history_timing as style, radius, space};
use crate::{hook, ui};
use gpui_kit::{
    BoxShadow, Context, FontFeatures, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, point, px,
};
use hushpen_store::history::Row;

#[derive(Clone)]
pub(super) struct Stage {
    pub key: &'static str,
    pub label: &'static str,
    color: u32,
    pub ms: i64,
}

impl Stage {
    pub fn percent(&self, total: i64) -> u32 {
        (100.0 * self.ms as f64 / total as f64).round() as u32
    }
}

// Live decoding can start before Stop. Its full duration isn't a share of the later wait.
pub(super) fn wait_budget(total: Option<i64>, stages: impl Iterator<Item = i64>) -> Option<i64> {
    total.filter(|ms| stages.fold(0_i64, i64::saturating_add) <= *ms)
}

pub(super) fn stages(row: &Row) -> impl Iterator<Item = Stage> + use<> {
    [
        ("speech", "Speech-to-text", style::SPEECH, row.transcribe_ms),
        ("cleanup", "AI cleanup", style::CLEANUP, row.cleanup_ms),
        (
            "network",
            "Network transfer",
            style::NETWORK,
            row.network_ms,
        ),
    ]
    .into_iter()
    .filter_map(|(key, label, color, ms)| {
        ms.filter(|&ms| ms > 0).map(|ms| Stage {
            key,
            label,
            color,
            ms,
        })
    })
}

pub(super) fn wait_label(row: &Row) -> Option<String> {
    match row.process_ms.filter(|&ms| ms > 0) {
        Some(ms) => Some(format!("{} wait", elapsed_seconds(ms))),
        None => stages(row).next().map(|_| "Timing".into()),
    }
}

#[derive(Clone)]
struct Card {
    palette: Palette,
    clip: i64,
    total: Option<i64>,
    stages: Vec<Stage>,
}

pub(super) fn wait_segment(palette: Palette, row: &Row, label: String) -> impl IntoElement + use<> {
    let card = Card {
        palette,
        clip: row.duration_ms,
        total: row.process_ms.filter(|&ms| ms > 0),
        stages: stages(row).collect(),
    };
    let segment = div()
        .id(hook::id("history.wait", &row.id))
        .test_support()
        .flex_none()
        .hover(move |s| s.text_color(palette.accent))
        .child(label);
    ui::tooltip_card(segment, move || card.clone())
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let heading = self.total.map_or_else(
            || "Timing".to_owned(),
            |ms| format!("Ready in {}", elapsed_seconds(ms)),
        );
        let mut card = div()
            .text_token(SECONDARY)
            .text_color(palette.label_secondary)
            .id("history.timing.tooltip")
            .test_support()
            .aria_label(heading.clone())
            .flex()
            .flex_col()
            .w(px(style::CARD_WIDTH))
            .p(px(space::MD))
            .gap(px(space::SM))
            .rounded(px(radius::GROUP))
            .border_1()
            .border_color(palette.separator)
            .bg(palette.menu)
            .shadow(vec![BoxShadow {
                color: palette.shadow.into(),
                offset: point(px(0.0), px(space::XS)),
                blur_radius: px(space::MD),
                spread_radius: px(0.0),
                inset: false,
            }])
            .font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::title(palette).child(heading))
                    .children(
                        (self.clip > 0).then(|| format!("{} clip", clip_duration(self.clip))),
                    ),
            );
        if !self.stages.is_empty() {
            // Zero bases leave exactly the width between gaps to divide by measured time.
            card = card.child(
                div()
                    .flex()
                    .h(px(style::BAR_HEIGHT))
                    .gap(px(space::XXS))
                    .rounded_full()
                    .overflow_hidden()
                    .children(self.stages.iter().map(|stage| {
                        div()
                            .h_full()
                            .flex_basis(px(0.0))
                            .flex_grow(stage.ms as f32)
                            .bg(theme::rgba_of(stage.color))
                    })),
            );
            let total = wait_budget(self.total, self.stages.iter().map(|s| s.ms));
            for stage in &self.stages {
                let mut value = elapsed_seconds(stage.ms);
                if let Some(ms) = total {
                    value.push_str(&format!(" · {}%", stage.percent(ms)));
                }
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .size(px(style::DOT))
                                .rounded_full()
                                .bg(theme::rgba_of(stage.color)),
                        )
                        .child(div().flex_1().text_color(palette.label).child(stage.label))
                        .child(value),
                );
            }
            if total.is_none() && self.total.is_some() {
                return card.child(
                    "These steps ran at the same time, or started before you stopped speaking, \
                     so they do not add up to the total.",
                );
            }
        }
        card.child("Wait until the result was ready.")
    }
}
