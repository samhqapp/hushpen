//! The History view: the list of transcripts at the left, and at the right the one that is open
//! with its Details ([`super::reader`]). Each side scrolls on its own. The search and the
//! buttons of the list are in the title bar of the window.

use super::day;
use super::{Answer, HEADING_HEIGHT, History, ROW_HEIGHT, STRIP_HEIGHT, Strip};
use crate::theme::{self, BODY, Palette, SMALL, StyledType, TOOLBAR_TITLE, radius, size, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FocusHandle, FontFeatures, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Role, StatefulInteractiveElement, Styled, Window,
    div, px,
};
use hushpen_core::export::Format;
use hushpen_core::{catalog, language};
use hushpen_store::history::Row;

const EMPTY_TEXT: &str = "No transcripts yet. Press Record on Home, or use your shortcut.";
const TITLE_CHARS: usize = 160;
/// How far the fill of a row stays from the edge of the card. The text of the row still starts
/// where the title of the card starts.
const ROW_INSET: f32 = space::SM;
/// The width of the reader for each point of the list. In the window of the default size, the
/// buttons under the text then fit on one line.
const READER_SHARE: f32 = 1.4;

/// What the list shows for a row.
pub fn title(row: &Row) -> String {
    if row.status == "cancelled" {
        return "Not transcribed".to_owned();
    }
    if let Some(text) = title_text(row) {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        return match line.char_indices().nth(TITLE_CHARS) {
            Some((end, _)) => format!("{}\u{2026}", &line[..end]),
            None => line,
        };
    }
    match (row.status.as_str(), row.error_code.as_deref()) {
        ("failed", Some(code)) => {
            let message = History::failure_message(code);
            let first = message.split(". ").next().unwrap_or(message);
            first.trim_end_matches('.').to_owned()
        }
        ("failed", None) => "Transcription failed".to_owned(),
        _ => "No text".to_owned(),
    }
}

fn title_text(row: &Row) -> Option<&str> {
    [&row.final_text, &row.rule_text, &row.raw_text]
        .into_iter()
        .flatten()
        .find(|text| !text.trim().is_empty())
        .map(String::as_str)
}

/// How the run ended, in words. The error code stays in the row, the log, and the export.
pub fn outcome(row: &Row) -> String {
    match row.status.as_str() {
        "cancelled" => "Canceled".to_owned(),
        "failed" => "Failed".to_owned(),
        _ => match row.insert_outcome.as_deref() {
            Some("pasted") => "Pasted".to_owned(),
            Some("copied_only") => "Copied, not pasted".to_owned(),
            Some("note") => "Saved as note".to_owned(),
            _ => "Saved".to_owned(),
        },
    }
}

/// `2025-06-01 09:15` in the time zone the system is set to.
pub fn when(created_at: i64) -> String {
    let offset = hushpen_platform::local_time::utc_offset_seconds(created_at.div_euclid(1000));
    when_at(created_at, offset)
}

/// The same for a given offset from UTC, in seconds.
pub fn when_at(created_at: i64, offset_seconds: i64) -> String {
    let local = u64::try_from(created_at.saturating_add(offset_seconds * 1000)).unwrap_or(0);
    let stamp = hushpen_store::time::iso_seconds(local);
    stamp[..16].replace('T', " ")
}

pub fn when_short(created_at: i64) -> String {
    let now = hushpen_store::history::now_ms();
    let offset = hushpen_platform::local_time::utc_offset_seconds(created_at.div_euclid(1000));
    // Compare local dates even if daylight saving changed since the recording.
    let current = hushpen_platform::local_time::utc_offset_seconds(now.div_euclid(1000));
    when_short_at(created_at, now + (current - offset) * 1000, offset)
}

pub(super) fn when_short_at(created_at: i64, now_ms: i64, offset_seconds: i64) -> String {
    let stamp = when_at(created_at, offset_seconds);
    let day = |ms: i64| (ms.div_euclid(1000) + offset_seconds).div_euclid(86_400);
    if day(created_at) == day(now_ms) {
        format!("Today {}", &stamp[11..])
    } else {
        stamp
    }
}

pub fn seconds(duration_ms: i64) -> String {
    format!("{:.1} s", duration_ms as f64 / 1000.0)
}

pub(super) fn clip_duration(duration_ms: i64) -> String {
    if duration_ms < 60_000 {
        return seconds(duration_ms);
    }
    let total_s = (duration_ms + 500) / 1000;
    format!("{}m {:02}s", total_s / 60, total_s % 60)
}

/// A measured time: "41 ms" under a second, else "1.6 s".
pub(super) fn elapsed(ms: i64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        clip_duration(ms)
    }
}

/// Where a row came from: the app name, or the word for a file, a read, or a meeting.
pub fn source(row: &Row) -> Option<String> {
    if row.kind == "meeting" {
        Some("Meeting".into())
    } else if is_import(row) {
        Some(FILE_SOURCE.into())
    } else if is_read(row) {
        Some(READ_SOURCE.into())
    } else {
        row.target_app
            .as_deref()
            .map(hushpen_platform::app_name::display_name)
    }
}

/// The line under the text of a row: "Mail, 09:15", or the name of the file it came from. A
/// result that is not the usual one follows, such as "Failed"; the rest is in the Details of the
/// row.
pub fn meta(row: &Row) -> String {
    let file = row.source_name.clone().filter(|_| is_import(row));
    let mut parts: Vec<String> = file.or_else(|| source(row)).into_iter().collect();
    parts.push(when(row.created_at)[11..].to_owned());
    let usual = row.status == "completed"
        && (row.kind != "dictation" || row.insert_outcome.as_deref() == Some("pasted"));
    if !usual {
        parts.push(outcome(row));
    }
    parts.join(", ")
}

pub const AUDIO_REMOVED: &str = "Audio removed";

/// The source word of a row transcribed in the Manual view, in place of the app name.
pub const FILE_SOURCE: &str = "File";

pub(super) fn is_import(row: &Row) -> bool {
    row.kind == "import"
}

/// The source word of a row spoken by Read aloud.
pub const READ_SOURCE: &str = "Read aloud";

pub(super) fn is_read(row: &Row) -> bool {
    row.kind == "read"
}

/// The name of the engine of a read. Reads made before Kokoro was the only engine keep theirs.
pub(super) fn engine_name(key: &str) -> String {
    match key {
        "kokoro" => "Kokoro",
        "phonon" => "Phonon",
        "neutts" => "NeuTTS",
        "system" => "System voice",
        "chatterbox-turbo" => "Chatterbox Turbo",
        "chatterbox-nano" => "Chatterbox Nano",
        other => other,
    }
    .to_owned()
}

/// The name the Models view gives a speech or cleanup model, or the id when the catalog lacks it.
pub(super) fn model_name(id: &str) -> String {
    let catalog = catalog::embedded();
    catalog
        .whisper(id)
        .or_else(|| catalog.llm(id))
        .map_or_else(|| id.to_owned(), |entry| entry.name.clone())
}

/// The name of a language code, as Home shows it.
pub(super) fn language_name(code: &str) -> String {
    match language::name(code) {
        Some(name) => name.to_owned(),
        None if code == language::AUTO => language::label(code).to_owned(),
        None => code.to_owned(),
    }
}

/// Digits of one width, so times line up and do not jump.
pub(super) fn tabular() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// What the reader says in place of the player, or `None` when the audio plays.
pub fn audio_note(row: &Row, available: bool) -> Option<String> {
    if available {
        return None;
    }
    Some(if is_import(row) {
        "Hushpen does not keep the audio of a file you transcribed, so it cannot be played or \
         transcribed again."
            .to_owned()
    } else if is_read(row) {
        let gone = if row.audio_removed_at.is_some() {
            AUDIO_REMOVED
        } else {
            "The audio of this read is not available"
        };
        format!("{gone}. Read aloud again speaks the text once more.")
    } else if row.audio_removed_at.is_some() {
        format!(
            "{AUDIO_REMOVED}. This transcript cannot be played or transcribed again. The setting \
             \u{201c}Keep dictation audio\u{201d} says how long audio stays."
        )
    } else {
        "The audio of this transcript is not available, so it cannot be played or transcribed \
         again."
            .to_owned()
    })
}

/// The search field for the title bar.
pub fn search_field(history: &Entity<History>, cx: &App) -> impl IntoElement + use<> {
    div()
        .w(px(size::SEARCH_FIELD_WIDTH))
        .child(ui::search_field(
            theme::palette(cx),
            hook::id("history", "search"),
            "Search transcripts",
            history.read(cx).search_input(),
        ))
}

/// The buttons for the title bar: Select and Clear all.
pub fn toolbar(history: &Entity<History>, cx: &App) -> [AnyElement; 2] {
    let palette = theme::palette(cx);
    let view = history.read(cx);
    let clear = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            // A refusal shows in the message row.
            let _ = history.update(cx, |history, cx| history.ask_clear(cx));
        }
    };
    let select = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| {
                let on = !history.selecting();
                history.set_selecting(on, cx);
            });
        }
    };
    let can_clear = view.total() > 0;
    let can_select = can_clear || !view.rows().is_empty() || view.selecting();
    ui::same_width(None, || {
        [
            ui::button(
                palette,
                hook::id("history", "select"),
                if view.selecting() { "Done" } else { "Select" },
                Kind::Plain,
                can_select.then_some(&view.focus.select),
                can_select,
                select,
            )
            .into_any_element(),
            ui::button(
                palette,
                hook::id("history", "clear"),
                "Clear all",
                Kind::Plain,
                can_clear.then_some(&view.focus.clear),
                can_clear,
                clear,
            )
            .into_any_element(),
        ]
    })
}

/// The page, which takes the whole height it gets.
pub fn render(history: &Entity<History>, window: &mut Window, cx: &mut App) -> AnyElement {
    if history.read(cx).page_due() {
        let history = history.clone();
        cx.defer(move |cx| history.update(cx, |history, cx| history.load_more(cx)));
    }
    let palette = theme::palette(cx);
    let notices = notices(palette, history, cx);
    let view = history.read(cx);
    let (none, open) = (
        view.rows().is_empty() && view.query().is_empty(),
        view.detail().cloned(),
    );
    let list = list(palette, history, cx);
    let reader = (!none).then(|| {
        let side = div().flex_grow(READER_SHARE).flex_basis(px(0.0)).min_w_0();
        match open {
            Some(row) => side
                .h_full()
                .child(super::reader::render(history, row, window, cx)),
            None => side,
        }
    });
    div()
        .flex()
        .flex_col()
        .gap(px(size::CARD_GAP))
        .size_full()
        .children(
            (!notices.is_empty())
                .then(|| ui::group(hook::id("history", "notices"), palette, notices)),
        )
        .child(
            div()
                .flex()
                .gap(px(size::CARD_GAP))
                .w_full()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex_grow(1.0)
                        .flex_basis(px(0.0))
                        .min_w_0()
                        .h_full()
                        .child(list),
                )
                .children(reader),
        )
        .into_any_element()
}

/// What asks for an answer or says what just happened, above both sides.
fn notices(palette: Palette, history: &Entity<History>, cx: &App) -> Vec<AnyElement> {
    let view = history.read(cx);
    let mut rows = Vec::new();
    if view.selecting() {
        rows.push(ui::same_width(None, || select_bar(palette, history, view)));
    }
    if let Some(notice) = view.notice() {
        rows.push(notice_row(
            palette,
            "notice",
            notice.to_owned(),
            Notice::Info,
        ));
    }
    if view.confirming_clear() {
        rows.push(ui::same_width(None, || {
            confirm_row(
                palette,
                history,
                view.total(),
                &view.focus.clear_confirm,
                &view.focus.clear_cancel,
            )
        }));
    }
    if view.can_undo() {
        rows.push(undo_row(palette, history, &view.focus.undo));
    }
    if let Some(message) = view.message() {
        rows.push(notice_row(
            palette,
            "message",
            message.to_owned(),
            Notice::Alert,
        ));
    }
    rows
}

/// The list card. Its title stays while the rows scroll.
fn list(palette: Palette, history: &Entity<History>, cx: &App) -> AnyElement {
    let view = history.read(cx);
    let searching = !view.query().is_empty();
    let title = if searching {
        "Search results"
    } else {
        "All dictations"
    };
    let drawn = view.window_rows();
    let space_of = |height: f32| (height > 0.0).then(|| div().flex_none().h(px(height)));
    let mut rows = div()
        .flex()
        .flex_col()
        .w_full()
        .pb(px(space::MD))
        .children(space_of(view.rows_height(0..drawn.start)));
    if view.rows().is_empty() {
        let (name, text) = if searching {
            (
                "no-results",
                format!("No transcripts match \u{201c}{}\u{201d}.", view.query()),
            )
        } else {
            ("empty", EMPTY_TEXT.to_owned())
        };
        rows = rows.child(
            div()
                .id(hook::id("history", name))
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .px(px(size::ROW_PADDING))
                .py(px(space::SM))
                .text_token(BODY)
                .text_color(palette.label_secondary)
                .child(text),
        );
    }
    let today = day::today();
    for index in drawn.clone() {
        let row = &view.rows()[index];
        rows = rows
            .children(
                view.has_heading(index)
                    .then(|| heading(palette, index, day::name(day::of(row.created_at), today))),
            )
            .child(entry_row(palette, history, view, index, row))
            .children(
                view.strips(&row.id)
                    .iter()
                    .map(|strip| ui::same_width(None, || strip_row(palette, history, strip))),
            );
    }
    rows = rows.children(space_of(view.rows_height(drawn.end..view.rows().len())));
    if view.has_more() {
        let more = {
            let history = history.clone();
            move |_: &mut Window, cx: &mut App| {
                history.update(cx, |history, cx| history.load_more(cx));
            }
        };
        rows = rows.child(
            div()
                .flex()
                .justify_center()
                .py(px(space::SM))
                .child(ui::button(
                    palette,
                    hook::id("history", "more"),
                    "Show more",
                    Kind::Plain,
                    Some(&view.focus.more),
                    true,
                    more,
                )),
        );
    }
    let card = ui::group_frame(hook::id("history", "list"), palette);
    // Beside the reader the card keeps one height, whatever the search finds.
    let card = if view.rows().is_empty() && !searching {
        card
    } else {
        card.h_full()
    };
    card.child(
        div()
            .id(hook::id("history", "list.heading"))
            .test_support()
            .role(Role::Heading)
            .aria_label(title)
            .flex_none()
            .px(px(size::ROW_PADDING))
            .pt(px(size::CARD_GAP))
            .pb(px(space::SM))
            .text_token(TOOLBAR_TITLE)
            .text_color(palette.label)
            .child(title),
    )
    .child(
        div()
            .id(hook::id("history", "rows"))
            .test_support()
            .relative()
            .flex_grow(1.0)
            .flex_shrink(1.0)
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&view.scroll)
            .child(rows)
            .child(ui::card_fade(&view.scroll, palette.group)),
    )
    .into_any_element()
}

/// The day above its first row.
fn heading(palette: Palette, index: usize, day: String) -> AnyElement {
    div()
        .id(hook::indexed("history", "day", index))
        .test_support()
        .role(Role::Heading)
        .aria_label(day.clone())
        .flex()
        .items_end()
        .flex_none()
        .h(px(HEADING_HEIGHT))
        .px(px(size::ROW_PADDING))
        .pb(px(space::XS))
        .child(ui::secondary(palette).child(day))
        .into_any_element()
}

/// A suggestion under its row: "Write “Zorvanta” instead of “Zorvonto”?" with Add, Never suggest
/// this, and ✕. On a hint for a real word, made while AI cleanup was off, Add fixes only this row.
fn strip_row(palette: Palette, history: &Entity<History>, strip: &Strip) -> AnyElement {
    let Strip { suggestion, focus } = strip;
    let id = suggestion.id;
    let text = format!(
        "Write \u{201c}{}\u{201d} instead of \u{201c}{}\u{201d}?",
        suggestion.write, suggestion.heard
    );
    let press = |answer: Answer| {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| history.answer_suggestion(id, answer, cx));
        }
    };
    let [add_focus, never_focus, hide_focus] = focus;
    div()
        .id(hook::id("history.suggestion", &id.to_string()))
        .test_support()
        .role(Role::Group)
        .aria_label(text.clone())
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(space::SM))
        .flex_none()
        .w_full()
        .h(px(STRIP_HEIGHT))
        .px(px(size::ROW_PADDING))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(ui::ROW_GAP))
                .child(ui::icon(palette, IconName::BookA))
                .child(ui::tooltip_if_cut(
                    ui::title(palette)
                        .id(hook::id("history.suggestion.text", &id.to_string()))
                        .flex_1()
                        .min_w_0()
                        .child(text.clone()),
                    text,
                ))
                .child(ui::icon_button(
                    palette,
                    hook::id("history.suggestion.hide", &id.to_string()),
                    IconName::X,
                    "Hide".to_owned(),
                    "Hide this suggestion",
                    hide_focus,
                    press(Answer::Hide),
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(space::SM))
                .pl(px(size::NAV_ICON + ui::ROW_GAP))
                .child(ui::button(
                    palette,
                    hook::id("history.suggestion.add", &id.to_string()),
                    "Add",
                    Kind::Default,
                    Some(add_focus),
                    true,
                    press(Answer::Add),
                ))
                .child(ui::button(
                    palette,
                    hook::id("history.suggestion.never", &id.to_string()),
                    "Never suggest this",
                    Kind::Plain,
                    Some(never_focus),
                    true,
                    press(Answer::Never),
                )),
        )
        .into_any_element()
}

/// A notice row of the History view, under the id `history.<name>`.
pub(super) fn notice_row(palette: Palette, name: &str, text: String, notice: Notice) -> AnyElement {
    ui::notice_row(palette, hook::id("history", name), text, notice, None)
}

/// The line above the list while rows are being chosen: how many, and the four formats.
fn select_bar(palette: Palette, history: &Entity<History>, view: &History) -> AnyElement {
    let all = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| history.toggle_select_all(cx));
        }
    };
    let count = view.selection().len();
    let text = match count {
        0 => "Choose transcripts to export.".to_owned(),
        count => format!("{count} selected"),
    };
    let can_all = !view.rows().is_empty();
    banner(
        palette,
        "select-bar",
        text,
        div()
            .flex_none()
            .flex()
            .gap(px(space::SM))
            .child(ui::button(
                palette,
                hook::id("history", "select-all"),
                "All",
                Kind::Plain,
                can_all.then_some(&view.focus.select_all),
                can_all,
                all,
            ))
            .child(format_buttons(
                palette,
                history,
                &view.focus.export_format,
                count > 0,
            )),
    )
}

/// One button for each export format. They write the rows that are selected, or the open one.
pub(super) fn format_buttons(
    palette: Palette,
    history: &Entity<History>,
    focus: &[FocusHandle; 4],
    enabled: bool,
) -> impl IntoElement + use<> {
    let mut group = div().flex_none().flex().gap(px(space::SM));
    for (format, focus) in Format::ALL.into_iter().zip(focus) {
        let press = {
            let history = history.clone();
            move |_: &mut Window, cx: &mut App| {
                // A refusal shows in the message row.
                let _ = history.update(cx, |history, cx| history.export(format, None, cx));
            }
        };
        group = group.child(ui::button(
            palette,
            hook::id("history", &format!("export-{}", format.extension())),
            format.label(),
            Kind::Plain,
            enabled.then_some(focus),
            enabled,
            press,
        ));
    }
    group
}

fn confirm_row(
    palette: Palette,
    history: &Entity<History>,
    total: i64,
    confirm_focus: &FocusHandle,
    cancel_focus: &FocusHandle,
) -> AnyElement {
    let confirm = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            let _ = history.update(cx, |history, cx| history.confirm_clear(cx));
        }
    };
    let cancel = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| history.cancel_clear(cx));
        }
    };
    let noun = if total == 1 {
        "transcript"
    } else {
        "transcripts"
    };
    banner(
        palette,
        "confirm",
        format!("Delete all {total} {noun} and their audio? This cannot be undone."),
        div()
            .flex_none()
            .flex()
            .gap(px(space::SM))
            .child(ui::button(
                palette,
                hook::id("history", "clear-cancel"),
                "Keep",
                Kind::Plain,
                Some(cancel_focus),
                true,
                cancel,
            ))
            .child(ui::button(
                palette,
                hook::id("history", "clear-confirm"),
                "Delete all",
                Kind::Plain,
                Some(confirm_focus),
                true,
                confirm,
            )),
    )
}

fn undo_row(palette: Palette, history: &Entity<History>, focus: &FocusHandle) -> AnyElement {
    let undo = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            let _ = history.update(cx, |history, cx| history.undo(cx));
        }
    };
    banner(
        palette,
        "undo-notice",
        "Transcript deleted.".to_owned(),
        ui::button(
            palette,
            hook::id("history", "undo"),
            "Undo",
            Kind::Plain,
            Some(focus),
            true,
            undo,
        ),
    )
}

/// A row with a sentence and the controls that answer it.
fn banner(
    palette: Palette,
    name: &'static str,
    text: String,
    controls: impl IntoElement,
) -> AnyElement {
    motion::joining(
        hook::id("history.joining", name),
        ui::row(palette)
            .id(hook::id("history", name))
            .test_support()
            .aria_label(text.clone())
            .child(ui::title(palette).flex_1().min_w_0().child(text))
            .child(controls),
    )
}

/// One row: its text, then where and when. The open one has the selection fill. While rows are
/// being chosen, a box leads the row and the chosen ones have the fill.
fn entry_row(
    palette: Palette,
    history: &Entity<History>,
    view: &History,
    index: usize,
    row: &Row,
) -> AnyElement {
    let selecting = view.selecting();
    let chosen = view.is_selected(&row.id);
    let filled = if selecting {
        chosen
    } else {
        view.detail().is_some_and(|open| open.id == row.id)
    };
    let press = {
        let (history, id) = (history.clone(), row.id.clone());
        move |cx: &mut App| {
            history.update(cx, |history, cx| {
                if selecting {
                    history.toggle_selected(&id, cx);
                } else {
                    let _ = history.open(&id, cx);
                }
            });
        }
    };
    let on_click = {
        let press = press.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| press(cx)
    };
    let neighbours = history.clone();
    let on_key = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
        let target = match event.keystroke.key.as_str() {
            "enter" | "space" => {
                press(cx);
                cx.stop_propagation();
                return;
            }
            "down" => index + 1,
            "up" if index > 0 => index - 1,
            _ => return,
        };
        // The list draws only the rows near the screen, so the neighbour may not be drawn yet.
        // The handle exists anyway: scroll to the row, and the next frame draws it focused.
        if let Some(handle) = neighbours.read(cx).reveal_row(target) {
            window.focus(&handle, cx);
            neighbours.update(cx, |history, cx| history.follow_focus(target, cx));
            window.refresh();
            cx.stop_propagation();
        }
    };
    let (headline, meta) = (title(row), meta(row));
    let has_text = row.kind == "meeting" || title_text(row).is_some();
    let id = hook::indexed("history", "row", index);
    let hover = (!filled).then(|| ui::hover_fill(&id, palette.hover(), radius::SELECTION));
    let element = div()
        .id(id)
        .relative()
        .test_support()
        .track_focus(&view.row_focus[index])
        .role(Role::Button)
        .aria_label(if filled {
            format!("{headline}, selected")
        } else {
            headline.clone()
        })
        .children(hover)
        .flex()
        .items_center()
        .gap(px(ui::ROW_GAP))
        .size_full()
        .px(px(size::ROW_PADDING - ROW_INSET))
        .rounded(px(radius::SELECTION))
        .cursor_pointer()
        .active(move |style| style.bg(palette.selection))
        .focus_visible(move |style| style.bg(palette.focus()))
        .on_click(on_click)
        .on_key_down(on_key)
        .children(selecting.then(|| {
            ui::icon(
                palette,
                if chosen {
                    IconName::SquareCheck
                } else {
                    IconName::Square
                },
            )
        }))
        .child(
            ui::text_column()
                .child(
                    ui::title(palette)
                        .id(hook::indexed("history", "name", index))
                        .test_support()
                        .aria_label(headline.clone())
                        .text_color(if has_text {
                            palette.label
                        } else {
                            palette.label_secondary
                        })
                        .child(headline),
                )
                .child(
                    ui::secondary(palette)
                        .id(hook::indexed("history", "meta", index))
                        .test_support()
                        .aria_label(meta.clone())
                        .text_token(SMALL)
                        .text_color(if filled {
                            palette.label_selected
                        } else {
                            palette.label_secondary
                        })
                        .font_features(tabular())
                        .child(meta),
                ),
        );
    div()
        .flex_none()
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(ROW_INSET))
        .child(if filled {
            element.bg(palette.selection)
        } else {
            element
        })
        .into_any_element()
}
