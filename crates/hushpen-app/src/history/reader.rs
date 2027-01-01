//! The right side of History: the open transcript with its buttons and its player, the Details
//! card under it, and the timed pieces of a transcribed file.

use super::panel::{
    audio_note, clip_duration, format_buttons, is_import, is_read, notice_row, source, tabular,
};
use super::playback::{self, KEY_STEP_MS, PlaybackInfo};
use super::{History, day, details};
use crate::controller::ReprocessState;
use crate::theme::{self, BODY, BUTTON, Palette, READER, StyledType, radius, size, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Role, StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_store::history::{Row, Segment};
use std::rc::Rc;

/// The widths of the two buttons whose label changes, so that nothing moves: "Copied" needs a
/// little more room than "Pause".
const COPY_WIDTH: f32 = 89.0;
const PLAY_WIDTH: f32 = 83.0;
const VERSION_WIDTH: f32 = 72.0;

/// One text of a transcript on its way from the voice to the final words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Version {
    /// The part of the id after `history.detail.`.
    pub key: &'static str,
    pub label: &'static str,
    pub text: String,
}

/// The texts of a row that differ, the final one first.
pub(super) fn versions(row: &Row) -> Vec<Version> {
    let mut versions: Vec<Version> = Vec::new();
    for (key, label, text) in [
        ("final", "Final", &row.final_text),
        ("llm", "Cleaned", &row.llm_text),
        ("rule", "Original", &row.rule_text),
        ("raw", "As heard", &row.raw_text),
    ] {
        if let Some(text) = text.as_ref().filter(|text| !text.trim().is_empty())
            && versions.iter().all(|other| other.text != *text)
        {
            versions.push(Version {
                key,
                label,
                text: text.clone(),
            });
        }
    }
    versions
}

/// "Said in Notes, 9.1 s": where the text comes from and how long the clip is.
fn origin(row: &Row) -> String {
    let source = source(row);
    let mut line = match source {
        Some(source) if is_read(row) || is_import(row) => {
            match row.source_name.as_deref().filter(|_| is_import(row)) {
                Some(file) => file.to_owned(),
                None => source,
            }
        }
        Some(app) => format!("Said in {app}"),
        None => "Dictation".to_owned(),
    };
    if row.duration_ms > 0 {
        line.push_str(", ");
        line.push_str(&clip_duration(row.duration_ms));
    }
    line
}

/// What stands in the place of the text of a row that has none.
fn no_text(row: &Row) -> String {
    match (row.status.as_str(), row.error_code.as_deref()) {
        ("cancelled", _) => "You canceled this one, so it was not transcribed.".to_owned(),
        ("failed", Some(code)) => History::failure_message(code).to_owned(),
        ("failed", None) => "Transcription failed.".to_owned(),
        _ => "No words were heard.".to_owned(),
    }
}

/// The start of a piece, which the database keeps as a signed number.
fn clock(ms: i64) -> String {
    playback::clock(u64::try_from(ms).unwrap_or(0))
}

/// The open transcript and its cards. They scroll together, apart from the list.
pub(super) fn render(
    history: &Entity<History>,
    row: Row,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = theme::palette(cx);
    // Another transcript fades in where the last one was.
    let shown = motion::change(
        hook::id("history", "reader.open"),
        row.id.clone(),
        motion::FAST,
        window,
        cx,
    );
    let view = history.read(cx);
    let report = (row.kind == "dictation").then(|| {
        let history = history.clone();
        div()
            .flex()
            .px(px(size::ROW_PADDING))
            .pt(px(space::MD))
            .pb(px(space::SM))
            .child(ui::button(
                palette,
                hook::id("history", "report"),
                "Save timing report",
                Kind::Plain,
                Some(&view.report_focus.open),
                true,
                move |window, cx| {
                    history.update(cx, |history, cx| history.open_report(window, cx));
                },
            ))
            .into_any_element()
    });
    let segments = view.detail_segments();
    div()
        .id(hook::id("history", "reader"))
        .test_support()
        .relative()
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&view.reader_scroll)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(size::CARD_GAP))
                .w_full()
                .opacity(motion::fade(shown))
                .child(text_card(palette, history, view, &row, cx))
                .child(details::card(palette, &row, report))
                .children((!segments.is_empty()).then(|| pieces(palette, segments))),
        )
        .child(ui::edge_fade(&view.reader_scroll, palette.content))
        .into_any_element()
}

/// The card with the text, its buttons, and what they say.
fn text_card(
    palette: Palette,
    history: &Entity<History>,
    view: &History,
    row: &Row,
    cx: &App,
) -> AnyElement {
    let versions = versions(row);
    let shown = versions
        .iter()
        .find(|version| version.key == view.version)
        .or(versions.first());
    let (key, text, tone) = match shown {
        Some(version) => (version.key, version.text.clone(), palette.label),
        None => ("note", no_text(row), palette.label_secondary),
    };
    let audio = view.audio_available(row, cx);
    let reprocess = view.reprocess_state(&row.id, cx);
    let running = matches!(reprocess, Some(ReprocessState::Running));
    let player = view.playback_info(row);

    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(space::LG))
        .w_full()
        .px(px(size::ROW_PADDING))
        .pb(px(size::ROW_PADDING))
        .children(version_row(palette, history, view, row, &versions, key))
        .child(
            div()
                .id(hook::id("history", &format!("detail.{key}")))
                .test_support()
                .aria_label(text.clone())
                .w_full()
                .text_token(READER)
                .text_color(tone)
                .child(text),
        )
        .child(buttons(
            palette,
            history,
            view,
            row,
            State {
                has_text: shown.is_some(),
                audio,
                running,
                playing: player.playing,
            },
        ));
    if view.playback.as_ref().is_some_and(|open| open.id == row.id) {
        body = body.child(player_bar(palette, history, view, &row.id, player));
    }
    let mut card = ui::group_frame(hook::id("history", "detail"), palette)
        .child(ui::card_head(
            palette,
            hook::id("history", "detail.when"),
            day::with_time(row.created_at, day::today()),
            origin(row),
            None,
        ))
        .child(body);
    if view.export_menu_open() && !view.selecting() {
        card = card.child(ui::line(palette)).child(export_row(
            palette,
            history,
            view,
            shown.is_some(),
        ));
    }
    let said = match reprocess {
        Some(ReprocessState::Running) => Some((
            "reprocess-status",
            "Transcribing again\u{2026}".to_owned(),
            Notice::Info,
        )),
        Some(ReprocessState::Failed(why)) => Some((
            "reprocess-failed",
            format!("Could not transcribe again. {why}"),
            Notice::Alert,
        )),
        None => None,
    };
    let note = audio_note(row, audio).map(|note| ("audio-missing", note, Notice::Info));
    for (name, text, notice) in said.into_iter().chain(note) {
        card = card
            .child(ui::line(palette))
            .child(wrapped_notice(palette, name, text, notice));
    }
    card.into_any_element()
}

/// A notice that shows whole in the narrow card, on as many lines as it needs.
fn wrapped_notice(palette: Palette, name: &str, text: String, notice: Notice) -> AnyElement {
    if notice == Notice::Failure {
        return notice_row(palette, name, text, notice);
    }
    let (role, tone) = match notice {
        Notice::Alert => (Role::Alert, palette.label),
        _ => (Role::Status, palette.label_secondary),
    };
    div()
        .id(hook::id("history", name))
        .test_support()
        .role(role)
        .aria_label(text.clone())
        .flex_none()
        .w_full()
        .px(px(size::ROW_PADDING))
        .py(px(space::MD))
        .text_token(BODY)
        .text_color(tone)
        .child(text)
        .into_any_element()
}

/// The choice between the texts of a row, and Undo cleanup while the cleaned one is final.
fn version_row(
    palette: Palette,
    history: &Entity<History>,
    view: &History,
    row: &Row,
    versions: &[Version],
    shown: &str,
) -> Option<AnyElement> {
    let cleaned = row.llm_outcome.as_deref() == Some("used");
    if versions.len() < 2 && !cleaned {
        return None;
    }
    let choices: Vec<_> = versions
        .iter()
        .map(|version| (version.key, version.label))
        .collect();
    let choice = (choices.len() > 1).then(|| {
        let history = history.clone();
        ui::segmented(
            palette,
            hook::id("history", "version"),
            "Text",
            &choices,
            VERSION_WIDTH,
            shown,
            &view.focus.version,
            move |key, _, cx| history.update(cx, |history, cx| history.show_version(key, cx)),
        )
    });
    let undo = cleaned.then(|| {
        ui::button(
            palette,
            hook::id("history", "undo-cleanup"),
            "Undo cleanup",
            Kind::Plain,
            Some(&view.focus.undo_cleanup),
            true,
            act(history, &row.id, |history, id, cx| {
                let _ = history.undo_cleanup(Some(id), cx);
            }),
        )
    });
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::SM))
            .children(choice)
            .children(undo)
            .into_any_element(),
    )
}

/// What `run` does to the row `id`, as the press of a button.
fn act(
    history: &Entity<History>,
    id: &str,
    run: fn(&mut History, &str, &mut Context<History>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let (history, id) = (history.clone(), id.to_owned());
    move |_, cx| history.update(cx, |history, cx| run(history, &id, cx))
}

struct State {
    has_text: bool,
    audio: bool,
    running: bool,
    playing: bool,
}

fn buttons(
    palette: Palette,
    history: &Entity<History>,
    view: &History,
    row: &Row,
    state: State,
) -> AnyElement {
    let focus = &view.focus;
    let copied = view.copied.as_deref() == Some(row.id.as_str());
    let copy = ui::wide_button(
        palette,
        hook::id("history", "copy"),
        if copied { "Copied" } else { "Copy" },
        if copied {
            IconName::Check
        } else {
            IconName::Copy
        },
        COPY_WIDTH,
        Kind::Default,
        Some(&focus.copy),
        state.has_text,
        act(history, &row.id, |history, id, cx| {
            history.copy_shown(id, cx);
        }),
    );
    let play = state.audio.then(|| {
        ui::wide_button(
            palette,
            hook::id("history", "play"),
            if state.playing { "Pause" } else { "Play" },
            if state.playing {
                IconName::Pause
            } else {
                IconName::Play
            },
            PLAY_WIDTH,
            Kind::Plain,
            Some(&focus.play),
            true,
            act(history, &row.id, |history, id, cx| {
                let _ = history.toggle_playback(Some(id), cx);
            }),
        )
    });
    let redo = if is_read(row) {
        ui::button(
            palette,
            hook::id("history", "read-again"),
            "Read aloud again",
            Kind::Plain,
            Some(&focus.read_again),
            state.has_text,
            act(history, &row.id, |history, id, cx| {
                let _ = history.read_again(Some(id), cx);
            }),
        )
        .into_any_element()
    } else {
        ui::button(
            palette,
            hook::id("history", "reprocess"),
            "Transcribe again",
            Kind::Plain,
            Some(&focus.reprocess),
            state.audio && !state.running,
            act(history, &row.id, |history, id, cx| {
                let _ = history.reprocess(Some(id), cx);
            }),
        )
        .into_any_element()
    };
    // The other three have a width of their own, so all five stay on one line.
    let (export, delete) = ui::same_width(None, || {
        let export = ui::button(
            palette,
            hook::id("history", "export"),
            "Export",
            Kind::Plain,
            Some(&focus.export),
            // While rows are being chosen, the bar above the list exports them.
            !view.selecting(),
            act(history, &row.id, |history, _, cx| {
                history.toggle_export_menu(cx);
            }),
        );
        let delete = ui::button(
            palette,
            hook::id("history", "delete"),
            "Delete",
            Kind::Plain,
            Some(&focus.delete),
            true,
            act(history, &row.id, |history, id, cx| {
                let _ = history.delete(Some(id), cx);
            }),
        );
        (export, delete)
    });
    div()
        .id(hook::id("history", "actions"))
        .test_support()
        .flex()
        .flex_wrap()
        // They stand on one line in the window of the default size.
        .gap(px(space::XS + space::XXS))
        .w_full()
        .child(copy)
        .children(play)
        .child(redo)
        .child(export)
        .child(delete)
        .into_any_element()
}

/// The formats, under the buttons, once Export was pressed.
fn export_row(
    palette: Palette,
    history: &Entity<History>,
    view: &History,
    has_text: bool,
) -> AnyElement {
    const TEXT: &str = "Export this transcript as";
    motion::joining(
        hook::id("history.joining", "export-bar"),
        div()
            .id(hook::id("history", "export-bar"))
            .test_support()
            .aria_label(TEXT)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::SM))
            .w_full()
            .px(px(size::ROW_PADDING))
            .py(px(space::MD))
            .text_token(BODY)
            .text_color(palette.label_secondary)
            .child(TEXT)
            .child(format_buttons(
                palette,
                history,
                &view.focus.export_format,
                has_text,
            )),
    )
}

/// The place in the recording, once Play was pressed.
fn player_bar(
    palette: Palette,
    history: &Entity<History>,
    view: &History,
    id: &str,
    info: PlaybackInfo,
) -> AnyElement {
    let fraction = match info.duration_ms {
        0 => 0.0,
        total => (info.position_ms as f32 / total as f32).clamp(0.0, 1.0),
    };
    let seek_bounds = Rc::clone(&view.seek_bounds);
    let seek_to = {
        let (history, id, bounds) = (history.clone(), id.to_owned(), Rc::clone(&seek_bounds));
        move |event: &ClickEvent, _: &mut Window, cx: &mut App| {
            // A key press clicks too, and it has no place along the bar.
            if event.mouse_position().is_none() {
                return;
            }
            let track = bounds.get();
            let width = f32::from(track.size.width);
            if width <= 0.0 {
                return;
            }
            let along = f32::from(event.position().x - track.origin.x) / width;
            history.update(cx, |history, cx| {
                let _ = history.seek_fraction(Some(&id), along, cx);
            });
        }
    };
    let seek_by_key = {
        let (history, id) = (history.clone(), id.to_owned());
        move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
            let step = match event.keystroke.key.as_str() {
                "left" => -KEY_STEP_MS,
                "right" => KEY_STEP_MS,
                _ => return,
            };
            history.update(cx, |history, cx| {
                let _ = history.seek_by(Some(&id), step, cx);
            });
            cx.stop_propagation();
        }
    };
    let time = format!(
        "{} / {}",
        playback::clock(info.position_ms),
        playback::clock(info.duration_ms)
    );
    let bar = div()
        .id(hook::id("history", "player"))
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .w_full()
        .child(
            div()
                .on_children_prepainted(move |children, _, _| {
                    if let Some(bar) = children.first() {
                        seek_bounds.set(*bar);
                    }
                })
                .id(hook::id("history", "seek"))
                .test_support()
                .role(Role::Slider)
                .aria_label("Seek")
                .track_focus(&view.focus.seek)
                .flex_1()
                .min_w_0()
                .h(px(size::BUTTON_HEIGHT))
                .flex()
                .items_center()
                .rounded(px(radius::BUTTON))
                .cursor_pointer()
                .focus_visible(move |style| style.bg(palette.focus()))
                .on_click(seek_to)
                .on_key_down(seek_by_key)
                .child(ui::track(palette, fraction)),
        )
        .child(
            ui::value(palette)
                .id(hook::id("history", "time"))
                .test_support()
                .aria_label(time.clone())
                .text_token(BUTTON)
                .font_features(tabular())
                .child(time),
        );
    let error = info.error.map(|error| {
        div()
            .id(hook::id("history", "player-error"))
            .test_support()
            .role(Role::Alert)
            .aria_label(error.clone())
            .text_token(BODY)
            .text_color(palette.label_secondary)
            .child(error)
    });
    motion::joining(
        hook::id("history.joining", "player"),
        div()
            .flex()
            .flex_col()
            .gap(px(space::SM))
            .child(bar)
            .children(error),
    )
}

/// The pieces of a transcribed file, each with the time it starts at.
fn pieces(palette: Palette, segments: &[Segment]) -> AnyElement {
    let mut card = ui::group_frame(hook::id("history", "pieces"), palette).child(ui::card_head(
        palette,
        hook::id("history", "pieces.heading"),
        "Text with times",
        "When each part starts in the file.",
        None,
    ));
    for (index, segment) in segments.iter().enumerate() {
        card = card.child(ui::line(palette)).child(
            div()
                .flex()
                .gap(px(space::LG))
                .w_full()
                .flex_none()
                .px(px(size::ROW_PADDING))
                .py(px(space::MD))
                .text_token(BODY)
                .child(
                    div()
                        .flex_none()
                        .min_w(px(PIECE_TIME_WIDTH))
                        .text_color(palette.label_secondary)
                        .font_features(tabular())
                        .child(clock(segment.start_ms)),
                )
                .child(
                    div()
                        .id(hook::id("history", &format!("detail.segment.{index}")))
                        .test_support()
                        .aria_label(segment.text.clone())
                        .flex_1()
                        .min_w_0()
                        .text_color(palette.label)
                        .child(segment.text.clone()),
                ),
        );
    }
    card.pb(px(space::SM)).into_any_element()
}

/// Room for "00:00", so the pieces start on one line.
const PIECE_TIME_WIDTH: f32 = 40.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    fn keys(row: &Row) -> Vec<&'static str> {
        versions(row).iter().map(|version| version.key).collect()
    }

    #[test]
    fn only_texts_that_differ_can_be_chosen() {
        let plain = Row {
            raw_text: text("hello"),
            rule_text: text("hello"),
            final_text: text("hello"),
            ..Row::default()
        };
        assert_eq!(keys(&plain), ["final"]);
        let cleaned = Row {
            raw_text: text("um hello"),
            rule_text: text("Um hello"),
            llm_text: text("Hello."),
            final_text: text("Hello."),
            ..Row::default()
        };
        assert_eq!(keys(&cleaned), ["final", "rule", "raw"]);
        // After Undo cleanup the cleaned text is one of the others.
        let undone = Row {
            final_text: text("Um hello"),
            ..cleaned
        };
        assert_eq!(keys(&undone), ["final", "llm", "raw"]);
        assert_eq!(keys(&Row::default()), [""; 0]);
    }

    #[test]
    fn the_line_under_the_time_says_where_the_words_come_from() {
        let said = Row {
            kind: "dictation".into(),
            target_app: text("Notes"),
            duration_ms: 9_100,
            ..Row::default()
        };
        assert_eq!(origin(&said), "Said in Notes, 9.1 s");
        let file = Row {
            kind: "import".into(),
            source_name: text("talk.mp3"),
            duration_ms: 125_000,
            ..Row::default()
        };
        assert_eq!(origin(&file), "talk.mp3, 2m 05s");
        let read = Row {
            kind: "read".into(),
            source_name: text("Heart"),
            ..Row::default()
        };
        assert_eq!(origin(&read), "Read aloud");
    }
}
