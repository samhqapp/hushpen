//! The History view: one group with the search box and a row for each transcript, or the detail
//! of one transcript.

use super::transcript::{Preview, Trigger};
use super::{Answer, History, ROW_HEIGHT, STRIP_HEIGHT, Strip};

use crate::{hook, motion};

use crate::theme::{self, Palette, size, space};

use crate::ui::{self, Kind, Notice};

use gpui_kit::TestSupportExt as _;

use gpui_kit::assets::IconName;

use gpui_kit::component::input::InputState;

use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, FontFeatures, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, RenderOnce, Role, StatefulInteractiveElement, Styled,
    Window, div, px, svg,
};

use hushpen_core::export::Format;

use hushpen_store::history::Row;

const EMPTY_TEXT: &str = "No transcripts yet. Press Record on Home, or use your shortcut.";

const TITLE_CHARS: usize = 160;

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

pub(super) fn elapsed_seconds(ms: i64) -> String {
    if (1..50).contains(&ms) {
        "<0.1 s".to_owned()
    } else {
        seconds(ms)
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

pub(super) struct ListMeta {
    pub parts: Vec<String>,
    wait: Option<usize>,
}

pub(super) fn list_meta_parts(row: &Row) -> ListMeta {
    let mut parts = vec![when_short(row.created_at)];
    parts.extend(source(row));
    if is_read(row) {
        parts.extend(row.model_id.as_deref().map(engine_name));
    }
    if is_import(row) || is_read(row) {
        parts.extend(row.source_name.clone());
    }
    if row.duration_ms > 0 {
        parts.push(clip_duration(row.duration_ms));
    }
    let wait = super::timing::wait_label(row).map(|label| {
        parts.push(label);
        parts.len() - 1
    });
    append_outcome(row, &mut parts);
    ListMeta { parts, wait }
}

pub(super) fn append_outcome(row: &Row, parts: &mut Vec<String>) {
    // A read is always spoken to the end; the source word says what it was.
    if !is_read(row) {
        parts.push(outcome(row));
    }
    if row.audio_removed_at.is_some() {
        parts.push(AUDIO_REMOVED.to_owned());
    }
}

pub fn meta(row: &Row) -> String {
    list_meta_parts(row).parts.join(" | ")
}

pub(super) fn meta_line(palette: Palette, parts: Vec<String>, wait: Option<(usize, &Row)>) -> Div {
    let mut line = ui::secondary(palette)
        .flex()
        .items_center()
        .gap(px(space::XS + 2.0))
        .font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
        .overflow_hidden()
        .whitespace_nowrap();
    for (index, part) in parts.into_iter().enumerate() {
        if index > 0 {
            let color = palette.label_tertiary;
            line = line.child(
                div()
                    .flex_none()
                    .w(px(1.0))
                    .h(px(10.0))
                    .rounded(px(0.5))
                    .bg(theme::faded(color, 0.3))
                    .py(px(2.0))
                    .child(div().size_full().bg(theme::faded(color, 0.7))),
            );
        }
        if let Some((_, row)) = wait.filter(|(at, _)| *at == index) {
            line = line.child(super::timing::wait_segment(palette, row, part));
        } else {
            line = line.child(div().min_w_0().truncate().child(part));
        }
    }
    line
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

/// What the detail view says in place of the player, or `None` when the audio plays.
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

pub fn render(history: &Entity<History>, _: &mut App) -> impl IntoElement + use<> {
    View {
        history: history.clone(),
        covered: ui::is_covered(),
    }
}

#[derive(IntoElement)]
struct View {
    history: Entity<History>,
    covered: bool,
}

impl RenderOnce for View {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let history = &self.history;
        let detail = history.read(cx).detail().cloned();
        let key = detail.as_ref().map_or("list", |row| row.id.as_str());
        let preview = window.use_keyed_state(
            hook::id(
                "history.transcript",
                if self.covered { "covered" } else { key },
            ),
            cx,
            |_, _| Preview::default(),
        );
        ui::covered(self.covered, || match detail {
            Some(row) => super::detail::detail_view(history, &preview, row, cx).into_any_element(),
            None => list_view(history, &preview, cx).into_any_element(),
        })
    }
}

struct Snapshot {
    /// The drawn rows, with the index of the first, and the height of the rows above and below.
    rows: Vec<Row>,
    first: usize,
    above: f32,
    below: f32,
    /// For each drawn row, its open suggestions.
    strips: Vec<Vec<Strip>>,
    row_focus: Vec<FocusHandle>,
    query: String,
    total: i64,
    has_more: bool,
    can_undo: bool,
    confirming: bool,
    message: Option<String>,
    notice: Option<String>,
    search: Entity<InputState>,
    selecting: bool,
    /// For each drawn row, whether it is selected.
    selected: Vec<bool>,
    selection_len: usize,
    select_focus: FocusHandle,
    select_all_focus: FocusHandle,
    format_focus: [FocusHandle; 4],
}

/// Stacks the rows of the list into a group. A transcript row draws its own line above it, so
/// every row is the same height, and the spacers that stand in for rows outside the screen take
/// no line: both pass `false`.
fn list_group(palette: Palette, rows: Vec<(AnyElement, bool)>) -> AnyElement {
    let mut frame = ui::group_frame(hook::id("history", "list"), palette);
    for (index, (row, lined)) in rows.into_iter().enumerate() {
        if index > 0 && lined {
            frame = frame.child(ui::line(palette));
        }
        frame = frame.child(row);
    }
    frame.into_any_element()
}

fn list_view(
    history: &Entity<History>,
    preview: &Entity<Preview>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    if history.read(cx).page_due() {
        let history = history.clone();
        cx.defer(move |cx| history.update(cx, |history, cx| history.load_more(cx)));
    }
    let palette = theme::palette(cx);
    let (snap, focus) = {
        let view = history.read(cx);
        let drawn = view.window_rows();
        (
            Snapshot {
                rows: view.rows()[drawn.clone()].to_vec(),
                first: drawn.start,
                above: view.rows_height(0..drawn.start),
                below: view.rows_height(drawn.end..view.rows().len()),
                strips: view.rows()[drawn.clone()]
                    .iter()
                    .map(|row| view.strips(&row.id).to_vec())
                    .collect(),
                row_focus: view.row_focus[drawn].to_vec(),
                query: view.query().to_owned(),
                total: view.total(),
                has_more: view.has_more(),
                can_undo: view.can_undo(),
                confirming: view.confirming_clear(),
                message: view.message().map(str::to_owned),
                notice: view.notice().map(str::to_owned),
                search: view.search_input().clone(),
                selecting: view.selecting(),
                selected: view.rows()[view.window_rows()]
                    .iter()
                    .map(|row| view.is_selected(&row.id))
                    .collect(),
                selection_len: view.selection().len(),
                select_focus: view.focus.select.clone(),
                select_all_focus: view.focus.select_all.clone(),
                format_focus: view.focus.export_format.clone(),
            },
            [
                view.focus.clear.clone(),
                view.focus.clear_confirm.clone(),
                view.focus.clear_cancel.clone(),
                view.focus.undo.clone(),
                view.focus.more.clone(),
            ],
        )
    };
    let [
        clear_focus,
        confirm_focus,
        cancel_focus,
        undo_focus,
        more_focus,
    ] = focus;
    let mut rows: Vec<(AnyElement, bool)> =
        vec![(toolbar(palette, history, &snap, &clear_focus), true)];
    if snap.selecting {
        rows.push((select_bar(palette, history, &snap), true));
    }
    if let Some(notice) = snap.notice.clone() {
        rows.push((notice_row(palette, "notice", notice, Notice::Info), true));
    }
    if snap.confirming {
        rows.push((
            confirm_row(palette, history, snap.total, &confirm_focus, &cancel_focus),
            true,
        ));
    }
    if snap.can_undo {
        rows.push((undo_row(palette, history, &undo_focus), true));
    }
    if let Some(message) = snap.message.clone() {
        rows.push((notice_row(palette, "message", message, Notice::Alert), true));
    }
    if snap.rows.is_empty() {
        let searching = !snap.query.is_empty();
        rows.push((
            notice_row(
                palette,
                if searching { "no-results" } else { "empty" },
                if searching {
                    format!("No transcripts match \u{201c}{}\u{201d}.", snap.query)
                } else {
                    EMPTY_TEXT.to_owned()
                },
                Notice::Info,
            ),
            true,
        ));
    }
    if snap.above > 0.0 {
        rows.push((
            div().flex_none().h(px(snap.above)).into_any_element(),
            false,
        ));
    }
    for (offset, (((row, focus), selected), strips)) in snap
        .rows
        .into_iter()
        .zip(snap.row_focus)
        .zip(snap.selected)
        .zip(snap.strips)
        .enumerate()
    {
        let mode = snap.selecting.then_some(selected);
        let entry = entry_row(
            palette,
            (history, preview),
            snap.first + offset,
            row,
            focus,
            mode,
            cx,
        );
        rows.push((
            if strips.is_empty() {
                entry
            } else {
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(entry)
                    .children(
                        strips
                            .into_iter()
                            .map(|strip| strip_row(palette, history, strip)),
                    )
                    .into_any_element()
            },
            false,
        ));
    }
    if snap.below > 0.0 {
        rows.push((
            div().flex_none().h(px(snap.below)).into_any_element(),
            false,
        ));
    }
    if snap.has_more {
        let more = {
            let history = history.clone();
            move |_: &mut Window, cx: &mut App| {
                history.update(cx, |history, cx| history.load_more(cx));
            }
        };
        rows.push((
            ui::row(palette)
                .justify_center()
                .child(ui::button(
                    palette,
                    hook::id("history", "more"),
                    "Show more",
                    Kind::Plain,
                    Some(&more_focus),
                    true,
                    more,
                ))
                .into_any_element(),
            true,
        ));
    }
    list_group(palette, rows)
}

/// A suggestion under its row: "Write “Zorvanta” instead of “Zorvonto”?" with Add, Never suggest
/// this, and ✕. On a hint for a real word, made while AI cleanup was off, Add fixes only this row.
fn strip_row(palette: Palette, history: &Entity<History>, strip: Strip) -> AnyElement {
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
    let [add_focus, never_focus, hide_focus] = &focus;
    ui::row(palette)
        .id(hook::id("history.suggestion", &id.to_string()))
        .test_support()
        .role(Role::Group)
        .aria_label(text.clone())
        .h(px(STRIP_HEIGHT))
        .child(ui::icon(palette, IconName::BookA))
        .child(ui::title(palette).flex_1().min_w_0().child(text))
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
        ))
        .child(ui::icon_button(
            palette,
            hook::id("history.suggestion.hide", &id.to_string()),
            IconName::X,
            "Hide".to_owned(),
            "Hide this suggestion",
            hide_focus,
            press(Answer::Hide),
        ))
        .into_any_element()
}

/// A notice row of the History view, under the id `history.<name>`.
pub(super) fn notice_row(palette: Palette, name: &str, text: String, notice: Notice) -> AnyElement {
    ui::notice_row(palette, hook::id("history", name), text, notice, None)
}

fn toolbar(
    palette: Palette,
    history: &Entity<History>,
    snap: &Snapshot,
    clear_focus: &FocusHandle,
) -> AnyElement {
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
    let can_select = snap.total > 0 || !snap.rows.is_empty() || snap.selecting;
    let can_clear = snap.total > 0;
    ui::row(palette)
        .id(hook::id("history", "toolbar"))
        .test_support()
        .child(
            div().flex_1().min_w_0().child(
                ui::field(
                    palette,
                    hook::id("history", "search"),
                    "Search transcripts",
                    &snap.search,
                )
                .prefix(ui::glyph(palette, IconName::Search)),
            ),
        )
        .child(ui::button(
            palette,
            hook::id("history", "select"),
            if snap.selecting { "Done" } else { "Select" },
            Kind::Plain,
            can_select.then_some(&snap.select_focus),
            can_select,
            select,
        ))
        .child(ui::button(
            palette,
            hook::id("history", "clear"),
            "Clear all",
            Kind::Plain,
            can_clear.then_some(clear_focus),
            can_clear,
            clear,
        ))
        .into_any_element()
}

/// The line above the list while rows are being chosen: how many, and the four formats.
fn select_bar(palette: Palette, history: &Entity<History>, snap: &Snapshot) -> AnyElement {
    let all = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| history.toggle_select_all(cx));
        }
    };
    let count = snap.selection_len;
    let text = match count {
        0 => "Choose transcripts to export.".to_owned(),
        count => format!("{count} selected"),
    };
    let can_all = !snap.rows.is_empty();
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
                can_all.then_some(&snap.select_all_focus),
                can_all,
                all,
            ))
            .child(format_buttons(
                palette,
                history,
                &snap.format_focus,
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
pub(super) fn banner(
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

fn entry_row(
    palette: Palette,
    (history, preview): (&Entity<History>, &Entity<Preview>),
    index: usize,
    mut row: Row,
    focus: FocusHandle,
    selection: Option<bool>,
    cx: &App,
) -> AnyElement {
    let id = row.id.clone();
    let selecting = selection.is_some();
    // While rows are being chosen, a press chooses the row instead of opening it.
    let open = {
        let history = history.clone();
        move |_: &mut Window, cx: &mut App| {
            let id = id.clone();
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
        let open = open.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| open(window, cx)
    };
    let neighbours = history.clone();
    let on_key = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
        let target = match event.keystroke.key.as_str() {
            "enter" | "space" => {
                open(window, cx);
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
            window.refresh();
            cx.stop_propagation();
        }
    };
    let headline = title(&row);
    let row_id = row.id.clone();
    let ListMeta { parts, wait } = list_meta_parts(&row);
    let detail_label = parts.join(" | ");
    let detail = meta_line(palette, parts, wait.map(|at| (at, &row)))
        .id(hook::indexed("history", "meta", index))
        .test_support()
        .aria_label(detail_label)
        .w_full();
    let label = match selection {
        Some(true) => format!("{headline}, selected"),
        _ => headline.clone(),
    };
    let glyph = match (selection, row.status.as_str()) {
        (Some(true), _) => IconName::SquareCheck,
        (Some(false), _) => IconName::Square,
        (None, "failed") => IconName::CircleAlert,
        (None, "cancelled") => IconName::X,
        (None, _) if is_read(&row) => IconName::Volume2,
        (None, _) => IconName::Clock,
    };
    let original = (!selecting && row.status != "cancelled")
        .then(|| {
            [&mut row.final_text, &mut row.rule_text, &mut row.raw_text]
                .into_iter()
                .find(|value| value.as_ref().is_some_and(|text| !text.trim().is_empty()))
                .and_then(Option::take)
                .map(gpui_kit::SharedString::from)
        })
        .flatten();
    let hovered = history.read(cx).hovered_row.as_ref() == Some(&row.id);
    let place = hook::id("history.hover", &row.id);
    let history = history.clone();
    let row_id_for_hover = row_id.clone();
    let on_hover = {
        let history = history.clone();
        move |inside: &bool, _: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| {
                if *inside {
                    history.hovered_row = Some(row_id_for_hover.clone());
                } else if history.hovered_row.as_ref() == Some(&row_id_for_hover) {
                    history.hovered_row = None;
                } else {
                    return;
                }
                cx.notify();
            });
        }
    };
    let element = div()
        .id(hook::indexed("history", "row", index))
        .test_support()
        .track_focus(&focus)
        .role(Role::Button)
        .aria_label(label)
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .gap(px(ui::ROW_GAP))
        .px(px(size::ROW_PADDING))
        .cursor_pointer()
        .on_hover(on_hover)
        .active(move |style| style.bg(palette.selection))
        .focus_visible(move |style| style.bg(palette.hover()))
        .on_click(on_click)
        .on_key_down(on_key);
    let id = hook::indexed("history", "name", index);
    let text = if let Some(full) = original {
        ui::text_column().child(Trigger {
            preview: preview.clone(),
            history,
            key: row_id.into(),
            id,
            palette,
            shortened: headline.ends_with('\u{2026}') && full.chars().nth(TITLE_CHARS).is_some(),
            display: headline.into(),
            full,
            element: ui::title(palette),
            interactive: false,
            suppressed: ui::is_covered(),
        })
    } else {
        ui::named_lines(palette, id, headline, None)
    }
    .child(detail);
    let element = element.child(ui::icon(palette, glyph)).child(text);
    let content = motion::moving(place, f32::from(hovered), motion::FAST, move |at| {
        let fill = if selection == Some(true) {
            palette.selection
        } else {
            theme::faded(palette.hover(), at)
        };
        element.bg(fill).children((!selecting).then(|| {
            div().flex_none().size(px(14.0)).child(
                svg()
                    .path(IconName::ChevronRight.path())
                    .size(px(14.0))
                    .left(px(3.0 * (at - 1.0)))
                    .text_color(palette.label_secondary)
                    .opacity(0.65 * at),
            )
        }))
    });
    // The line sits outside the focus fill, so it spans the group like every other line.
    div()
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(ui::line(palette))
        .child(content)
        .into_any_element()
}
