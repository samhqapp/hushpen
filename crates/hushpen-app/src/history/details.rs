//! The Details card of the open transcript: what ran for it, and how long each step took. A fact
//! that is not known is not drawn.

use super::panel::{
    FILE_SOURCE, clip_duration, elapsed, engine_name, is_import, is_read, language_name,
    model_name, outcome,
};
use crate::hook;
use crate::theme::{self, BODY, Palette, StyledType, history_timing as style, size, space};
use crate::ui;
use gpui_kit::{
    AnyElement, FontFeatures, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};
use hushpen_store::history::{self, Facts, MicKind, Place, Row};

/// One row of the card. `color` is the color of the step in the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fact {
    pub key: &'static str,
    pub label: &'static str,
    pub value: String,
    color: Option<u32>,
}

/// A measured step that counts in the wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stage {
    pub key: &'static str,
    label: &'static str,
    color: u32,
    pub ms: i64,
}

impl Stage {
    pub fn percent(self, total: i64) -> u32 {
        (100.0 * self.ms as f64 / total as f64).round() as u32
    }
}

pub(super) fn stages(row: &Row) -> Vec<Stage> {
    [
        ("speech", "Speech to text", style::SPEECH, row.transcribe_ms),
        ("cleanup", "AI cleanup", style::CLEANUP, row.cleanup_ms),
        ("network", "Network", style::NETWORK, row.network_ms),
    ]
    .into_iter()
    .filter_map(|(key, label, color, ms)| {
        let ms = ms.filter(|&ms| ms > 0)?;
        Some(Stage {
            key,
            label,
            color,
            ms,
        })
    })
    .collect()
}

/// The wait the steps are shares of. Live decoding can start before Stop, and its full time is
/// then no share of the later wait.
pub(super) fn wait_budget(row: &Row, stages: &[Stage]) -> Option<i64> {
    let spent = stages
        .iter()
        .fold(0_i64, |sum, stage| sum.saturating_add(stage.ms));
    wait(row).filter(|&ms| spent <= ms)
}

pub(super) fn wait(row: &Row) -> Option<i64> {
    row.process_ms.filter(|&ms| ms > 0)
}

/// How long the end of the recording and the insert took, from the step times of a dictation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Ends {
    pub finish_ms: Option<i64>,
    pub insert_ms: Option<i64>,
}

pub(super) fn ends(row: &Row) -> Ends {
    let line = row.stages.as_deref().unwrap_or_default();
    let at = |name: &str| {
        line.split_whitespace()
            .find_map(|step| step.strip_prefix(name)?.strip_prefix('='))
            .and_then(|ms| ms.parse::<i64>().ok())
            .filter(|ms| *ms >= 0)
    };
    Ends {
        finish_ms: at("flushed"),
        insert_ms: at("insert_start")
            .zip(at("insert_end"))
            .map(|(start, end)| end - start)
            .filter(|ms| *ms >= 0),
    }
}

/// The rows of the card in their order.
pub(super) fn facts(row: &Row) -> Vec<Fact> {
    let mut rows = Vec::new();
    let mut add = |key, label, value: Option<String>, color| {
        rows.extend(value.filter(|value| !value.is_empty()).map(|value| Fact {
            key,
            label,
            value,
            color,
        }));
    };
    let ran = row.facts.clone().unwrap_or_default();
    let (read, import) = (is_read(row), is_import(row));
    add("wait", "Wait after you stop", wait(row).map(elapsed), None);
    let stages = stages(row);
    let budget = wait_budget(row, &stages);
    for stage in stages {
        let mut value = elapsed(stage.ms);
        if let Some(total) = budget {
            value.push_str(&format!(", {}%", stage.percent(total)));
        }
        add(stage.key, stage.label, Some(value), Some(stage.color));
    }
    let ends = ends(row);
    add(
        "finish",
        "Ending the recording",
        ends.finish_ms.map(elapsed),
        None,
    );
    add(
        "insert",
        "Putting it in the app",
        ends.insert_ms.map(elapsed),
        None,
    );
    add(
        "duration",
        if read || import {
            "Clip length"
        } else {
            "You spoke"
        },
        (row.duration_ms > 0).then(|| clip_duration(row.duration_ms)),
        None,
    );
    add("speed", "Speed", speed(row), None);
    if !read {
        let words = history::word_count(row.final_text.as_deref());
        add(
            "words",
            "Words",
            (words > 0).then(|| words.to_string()),
            None,
        );
        add(
            "pace",
            "Words per minute",
            (words > 0 && row.duration_ms >= 1000)
                .then(|| (words * 60_000 / row.duration_ms).to_string()),
            None,
        );
    }
    let model = row.model_id.as_deref();
    if read {
        add("engine", "Voice model", model.map(engine_name), None);
        add("voice", "Voice", row.source_name.clone(), None);
    } else {
        add("model", "Speech model", model.map(model_name), None);
        add("load", "Speech model load", load(&ran), None);
        add(
            "cleanup-model",
            "Cleanup model",
            ran.cleanup_model.as_deref().map(model_name),
            None,
        );
    }
    let place = |place: Option<Place>| place.map(|place| place_name(place).to_owned());
    if ran.cleanup_on.is_none() || ran.cleanup_on == ran.speech_on {
        add("place", "Ran on", place(ran.speech_on), None);
    } else {
        add("place", "Speech ran on", place(ran.speech_on), None);
        add(
            "cleanup-place",
            "Cleanup ran on",
            place(ran.cleanup_on),
            None,
        );
    }
    add(
        "chip",
        "Speech ran with",
        ran.gpu
            .map(|gpu| if gpu { "Graphics chip" } else { "Processor" }.to_owned()),
        None,
    );
    add(
        "microphone",
        "Microphone",
        ran.microphone.map(|kind| mic_name(kind).to_owned()),
        None,
    );
    add(
        "language",
        "Language",
        row.language_detected
            .as_deref()
            .or(row.language_requested.as_deref())
            .map(language_name),
        None,
    );
    if import {
        add("file", FILE_SOURCE, row.source_name.clone(), None);
    }
    add(
        "app",
        "App",
        row.target_app
            .as_deref()
            .map(hushpen_platform::app_name::display_name),
        None,
    );
    if !read {
        add("status", "Result", Some(outcome(row)), None);
    }
    add("version", "Hushpen version", ran.app_version, None);
    rows
}

/// How many times faster than the clip the speech model was.
fn speed(row: &Row) -> Option<String> {
    let ms = row.transcribe_ms.filter(|&ms| ms > 0)?;
    let times = (row.duration_ms > 0).then(|| row.duration_ms as f64 / ms as f64)?;
    Some(if times < 10.0 {
        format!("{times:.1}x real time")
    } else {
        format!("{times:.0}x real time")
    })
}

fn load(ran: &Facts) -> Option<String> {
    Some(match (ran.in_memory?, ran.load_ms) {
        (true, None) => "Already in memory".to_owned(),
        (true, Some(ms)) => {
            format!("{} while you spoke", elapsed(i64::try_from(ms).ok()?))
        }
        (false, Some(ms)) => elapsed(i64::try_from(ms).ok()?),
        (false, None) => "Loaded for this one".to_owned(),
    })
}

fn place_name(place: Place) -> &'static str {
    match place {
        Place::Here => "This computer",
        Place::Device => "Another device of yours",
        Place::Server => "Your AI server",
    }
}

fn mic_name(kind: MicKind) -> &'static str {
    match kind {
        MicKind::BuiltIn => "Built in",
        MicKind::Usb => "USB",
        MicKind::Bluetooth => "Bluetooth",
        MicKind::Other => "Other",
    }
}

/// The card with `last` as its last row.
pub(super) fn card(palette: Palette, row: &Row, last: Option<AnyElement>) -> AnyElement {
    let mut card = ui::group_frame(hook::id("history", "details"), palette).child(ui::card_head(
        palette,
        hook::id("history", "details.heading"),
        "Details",
        "What ran for this text.",
        None,
    ));
    for fact in facts(row) {
        let bar = (fact.key == "wait").then(|| bar(palette, row));
        card = card
            .child(ui::line(palette))
            .child(fact_row(palette, fact))
            .children(bar.flatten());
    }
    if let Some(last) = last {
        card = card.child(ui::line(palette)).child(last);
    }
    card.pb(px(space::SM)).into_any_element()
}

fn fact_row(palette: Palette, fact: Fact) -> AnyElement {
    let value = div()
        .id(hook::id("history", &format!("detail.{}", fact.key)))
        .test_support()
        .aria_label(fact.value.clone())
        .flex_1()
        .min_w_0()
        .truncate()
        .text_right()
        .text_color(palette.label)
        .font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
    div()
        .id(hook::id("history", &format!("detail.{}.row", fact.key)))
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .w_full()
        .flex_none()
        .min_h(px(size::CARD_ROW_HEIGHT))
        .px(px(size::ROW_PADDING))
        .text_token(BODY)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .whitespace_nowrap()
                .text_color(palette.label_secondary)
                .children(fact.color.map(|color| {
                    div()
                        .size(px(style::DOT))
                        .rounded_full()
                        .bg(theme::rgba_of(color))
                }))
                .child(fact.label),
        )
        .child(ui::tooltip_if_cut(
            value.child(fact.value.clone()),
            fact.value,
        ))
        .into_any_element()
}

/// The wait as one bar: a part for each step, and the rest of the wait in gray.
fn bar(palette: Palette, row: &Row) -> Option<AnyElement> {
    let stages = stages(row);
    if stages.is_empty() {
        return None;
    }
    let budget = wait_budget(row, &stages);
    let spent: i64 = stages.iter().map(|stage| stage.ms).sum();
    let rest = budget.map(|total| total - spent).filter(|&ms| ms > 0);
    // A zero basis leaves exactly the width between the gaps to divide by measured time.
    let part = |ms: i64, fill| {
        div()
            .h_full()
            .flex_basis(px(0.0))
            .flex_grow(ms as f32)
            .bg(fill)
    };
    Some(
        div()
            .id(hook::id("history", "detail.bar"))
            .test_support()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .gap(px(space::SM))
            .px(px(size::ROW_PADDING))
            .pb(px(space::MD))
            .child(
                div()
                    .flex()
                    .h(px(style::BAR_HEIGHT))
                    .gap(px(space::XXS))
                    .rounded_full()
                    .overflow_hidden()
                    .children(
                        stages
                            .iter()
                            .map(|stage| part(stage.ms, theme::rgba_of(stage.color))),
                    )
                    .children(rest.map(|ms| part(ms, palette.control))),
            )
            .children(budget.is_none().then(|| {
                ui::secondary(palette).whitespace_normal().child(
                    "Some steps ran while you spoke, so together they take longer than the wait.",
                )
            }))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Row {
        Row {
            kind: "dictation".into(),
            status: "completed".into(),
            duration_ms: 9_000,
            transcribe_ms: Some(300),
            cleanup_ms: Some(1_600),
            network_ms: Some(100),
            process_ms: Some(2_000),
            stages: Some("flushed=41 speech=212 insert_start=481 field=530 insert_end=533".into()),
            model_id: Some(hushpen_core::catalog::SPEECH_DEFAULT.into()),
            language_detected: Some("en".into()),
            final_text: Some("one two three four five six seven eight nine".into()),
            insert_outcome: Some("pasted".into()),
            facts: Some(Facts {
                app_version: Some("1.4.2".into()),
                speech_on: Some(Place::Here),
                cleanup_on: Some(Place::Here),
                gpu: Some(true),
                in_memory: Some(true),
                microphone: Some(MicKind::Usb),
                ..Facts::default()
            }),
            ..Row::default()
        }
    }

    fn shown(row: &Row) -> Vec<(&'static str, String)> {
        facts(row)
            .into_iter()
            .map(|fact| (fact.label, fact.value))
            .collect()
    }

    #[test]
    fn the_card_shows_each_measured_step_and_what_ran() {
        let expected = [
            ("Wait after you stop", "2.0 s"),
            ("Speech to text", "300 ms, 15%"),
            ("AI cleanup", "1.6 s, 80%"),
            ("Network", "100 ms, 5%"),
            ("Ending the recording", "41 ms"),
            ("Putting it in the app", "52 ms"),
            ("You spoke", "9.0 s"),
            ("Speed", "30x real time"),
            ("Words", "9"),
            ("Words per minute", "60"),
            ("Speech model", "Parakeet v3 Q4"),
            ("Speech model load", "Already in memory"),
            ("Ran on", "This computer"),
            ("Speech ran with", "Graphics chip"),
            ("Microphone", "USB"),
            ("Language", "English"),
            ("Result", "Pasted"),
            ("Hushpen version", "1.4.2"),
        ]
        .map(|(label, value)| (label, value.to_owned()));
        assert_eq!(shown(&row()), expected);
    }

    #[test]
    fn a_fact_that_is_not_known_has_no_row() {
        let bare = Row {
            kind: "dictation".into(),
            status: "cancelled".into(),
            network_ms: Some(0),
            stages: Some("flushed=x insert_start=9 insert_end=3".into()),
            ..Row::default()
        };
        assert_eq!(shown(&bare), [("Result", "Canceled".to_owned())]);
    }

    #[test]
    fn work_that_began_while_the_person_spoke_is_no_share_of_the_wait() {
        let row = Row {
            process_ms: Some(500),
            transcribe_ms: Some(450),
            cleanup_ms: Some(300),
            ..row()
        };
        assert_eq!(wait_budget(&row, &stages(&row)), None);
        assert!(shown(&row).iter().all(|(_, value)| !value.contains('%')));
    }

    #[test]
    fn a_cleanup_on_another_computer_gets_its_own_row() {
        let mut row = row();
        let ran = row.facts.as_mut().unwrap();
        ran.cleanup_on = Some(Place::Server);
        ran.in_memory = Some(false);
        ran.load_ms = Some(840);
        let rows = shown(&row);
        for expected in [
            ("Speech ran on", "This computer"),
            ("Cleanup ran on", "Your AI server"),
            ("Speech model load", "840 ms"),
        ] {
            assert!(
                rows.contains(&(expected.0, expected.1.to_owned())),
                "{rows:?}"
            );
        }
    }
}
