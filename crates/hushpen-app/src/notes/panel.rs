//! The Notes view: the search and the two record buttons, a row for each note and meeting, and
//! the detail of the open one.

use super::{Entry, Notes, Open, OpenModels, moment};
use crate::history::panel::{when, when_short};
use crate::hook;
use crate::theme::{self, Palette, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::meeting::notes::{Format, Turn};
use hushpen_core::notes::Kind as NoteKind;
use hushpen_store::history::Segment;
use hushpen_store::meeting::{Meeting, State};
use hushpen_store::note::Note;

const EMPTY_TEXT: &str = "No notes yet. Press New note, or start a dictation with \u{201c}Take \
    a note\u{201d} and a pause.";
/// While Voice notes is off in the settings.
const EMPTY_OFF: &str = "No notes yet. Press New note to record one.";
const NOT_FOUND: &str = "Nothing matches this search.";

pub fn render(notes: &Entity<Notes>, cx: &mut App) -> impl IntoElement + use<> {
    let open = notes.read(cx).open().cloned();
    let detail = open.is_some();
    let palette = theme::palette(cx);
    let mut rows = match open {
        Some(open) => detail_rows(palette, notes, open, cx),
        None => list_rows(palette, notes, cx),
    };
    let view = notes.read(cx);
    let meetings = view.meetings.read(cx);
    let problem = meetings.problem().filter(|_| !detail);
    if let Some(message) = view.message().or(problem) {
        let id = hook::id("notes", "message");
        let fix = (view.message().is_none() && meetings.sound_not_allowed()).then(|| {
            ui::button(
                palette,
                hook::id("notes", "sound"),
                "Open Settings",
                Kind::Plain,
                Some(&view.focus.next),
                true,
                |_, _| open_sound_settings(),
            )
            .into_any_element()
        });
        let row = ui::notice_row(palette, id, message.to_owned(), Notice::Alert, fix);
        rows.insert(1, row);
    }
    let id = if detail { "detail" } else { "list" };
    ui::group(hook::id("notes", id), palette, rows)
}

/// "Screen & System Audio Recording" in System Settings. Without the guide beside it, which would
/// ask to drag Hushpen to the list for the screen, and a call needs only the sound.
fn open_sound_settings() {
    let url = sam_permissions::Pane::ScreenRecording.settings_url("");
    if let Err(error) = hushpen_platform::permissions::open_url(&url) {
        log::warn!("System Settings did not open: {error}");
    }
}

/// A press that calls `run` on the view.
fn act(
    notes: &Entity<Notes>,
    run: impl Fn(&mut Notes, &mut Window, &mut Context<Notes>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let notes = notes.clone();
    move |window: &mut Window, cx: &mut App| notes.update(cx, |notes, cx| run(notes, window, cx))
}

fn list_rows(palette: Palette, notes: &Entity<Notes>, cx: &App) -> Vec<AnyElement> {
    let view = notes.read(cx);
    let recording = view.meetings.read(cx).recording();
    let noting = view.controller.read(cx).recording_note();
    let toolbar = ui::row(palette)
        .id(hook::id("notes", "toolbar"))
        .test_support()
        .gap(px(space::SM))
        .child(div().flex_1().min_w_0().child(ui::search_field(
            palette,
            hook::id("notes", "search"),
            "Search notes",
            view.search_input(),
        )))
        .child(ui::button(
            palette,
            hook::id("notes", "meeting"),
            if recording {
                "Stop recording"
            } else {
                "Record meeting"
            },
            Kind::Plain,
            Some(&view.focus.meeting),
            true,
            act(notes, |notes, _, cx| notes.record_meeting(cx)),
        ))
        .child(ui::button(
            palette,
            hook::id("notes", "new"),
            if noting { "Save note" } else { "New note" },
            Kind::Default,
            Some(&view.focus.note),
            true,
            act(notes, |notes, _, cx| notes.record_note(cx)),
        ))
        .into_any_element();
    let mut rows = vec![toolbar];
    if view.can_undo() {
        let undo = ui::button(
            palette,
            hook::id("notes", "undo"),
            "Undo",
            Kind::Plain,
            Some(&view.focus.undo),
            true,
            act(notes, |notes, _, cx| notes.undo(cx)),
        );
        rows.push(ui::notice_row(
            palette,
            hook::id("notes", "undo.row"),
            "Note deleted.".to_owned(),
            Notice::Info,
            Some(undo.into_any_element()),
        ));
    }
    if view.entries().is_empty() {
        let searching = !view.search_input().read(cx).value().trim().is_empty();
        let text = match (searching, view.detects()) {
            (true, _) => NOT_FOUND,
            (false, true) => EMPTY_TEXT,
            (false, false) => EMPTY_OFF,
        };
        rows.push(ui::notice_row(
            palette,
            hook::id("notes", "empty"),
            text.to_owned(),
            Notice::Info,
            None,
        ));
    }
    let entries = view.entries().iter().zip(&view.row_focus).enumerate();
    rows.extend(entries.map(|(index, (entry, focus))| {
        let (icon, title, detail) = match entry {
            Entry::Note(note) => (icon_of(note.kind), &note.title, note_line(note)),
            Entry::Meeting(meeting) => {
                let status = status_of(view, meeting, cx).map(|status| status.text);
                (
                    IconName::Users,
                    &meeting.title,
                    meeting_line(meeting, status),
                )
            }
        };
        let id = entry.id().to_owned();
        let open = act(notes, move |notes, window, cx| notes.show(&id, window, cx));
        let row_id = hook::indexed("notes", "row", index);
        ui::row(palette)
            .relative()
            .child(ui::hover_fill(&row_id, palette.hover(), 0.0))
            .id(row_id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{title}, {detail}"))
            .track_focus(focus)
            .cursor_pointer()
            .active(move |style| style.bg(palette.hover()))
            .focus_visible(move |style| style.bg(palette.hover()))
            .on_click(move |_, window, cx| open(window, cx))
            .child(ui::icon(palette, icon))
            .child(ui::named_lines(
                palette,
                hook::indexed("notes", "title", index),
                title.clone(),
                Some((hook::indexed("notes", "line", index), detail)),
            ))
            .into_any_element()
    }));
    rows
}

fn icon_of(kind: NoteKind) -> IconName {
    match kind {
        NoteKind::Note => IconName::NotebookPen,
        NoteKind::Todo => IconName::SquareCheck,
        NoteKind::Reminder => IconName::Clock,
    }
}

/// "Today 09:15 · Reminder · 1 of 3 done · #home".
pub(super) fn note_line(note: &Note) -> String {
    let mut parts = vec![when_short(note.created_at)];
    if let Some(at) = note.remind_at {
        parts.push(format!("Reminder at {}", when(at)));
    } else if note.kind == NoteKind::Reminder {
        parts.push("Reminder".to_owned());
    }
    if !note.items.is_empty() {
        let done = note.items.iter().filter(|item| item.done).count();
        parts.push(format!("{done} of {} done", note.items.len()));
    }
    parts.extend(note.tags.iter().map(|tag| format!("#{tag}")));
    parts.join(" \u{b7} ")
}

fn meeting_line(meeting: &Meeting, status: Option<String>) -> String {
    let mut parts = vec![when_short(meeting.started_at)];
    if meeting.duration_ms > 0 {
        parts.push(moment(meeting.duration_ms));
    }
    parts.extend(status);
    parts.join(" \u{b7} ")
}

/// What a meeting still waits for.
struct Status {
    text: String,
    failed: bool,
    /// The button that moves it on.
    next: Option<Next>,
}

#[derive(Clone, Copy)]
enum Next {
    Stop,
    Models,
    Retry,
}

/// `None` once the meeting is transcribed.
fn status_of(view: &Notes, meeting: &Meeting, cx: &App) -> Option<Status> {
    let meetings = view.meetings.read(cx);
    let status = |text: String, next: Option<Next>| {
        Some(Status {
            text,
            failed: meeting.state == State::Failed,
            next,
        })
    };
    match meeting.state {
        State::Ready => None,
        State::Recording => {
            let text = if meeting.system_path.is_some() {
                "Recording"
            } else {
                "Recording your microphone only, not the computer's sound"
            };
            status(text.to_owned(), Some(Next::Stop))
        }
        State::Waiting if meetings.writing() == Some(&meeting.id) => {
            status("Transcribing\u{2026}".to_owned(), None)
        }
        State::Waiting => match meetings.blocker(cx) {
            Some(why) => status(why.message, why.models_link.then_some(Next::Models)),
            None => status("Waiting to be transcribed".to_owned(), None),
        },
        State::Failed => {
            let failed = || "The meeting could not be transcribed.".to_owned();
            let text = meeting.error.clone().unwrap_or_else(failed);
            let retry = text != crate::meetings::RECORDING_DELETED;
            status(text, retry.then_some(Next::Retry))
        }
    }
}

fn detail_rows(palette: Palette, notes: &Entity<Notes>, open: Open, cx: &App) -> Vec<AnyElement> {
    let view = notes.read(cx);
    let (line, written) = match &open {
        Open::Note { note, .. } => (note_line(note), true),
        Open::Meeting { meeting, notes, .. } => {
            (meeting_line(meeting, None), !notes.turns.is_empty())
        }
    };
    let back = ui::back_button(
        palette,
        hook::id("notes", "back"),
        Some(&view.focus.back),
        act(notes, |notes, _, cx| notes.close(cx)),
    );
    let copy = ui::icon_button_enabled(
        palette,
        hook::id("notes", "copy"),
        IconName::Copy,
        "Copy text".to_owned(),
        if written {
            "Copy"
        } else {
            "There is no text to copy yet"
        },
        &view.focus.copy,
        written,
        act(notes, |notes, _, cx| notes.copy(cx)),
    );
    let delete = ui::icon_button(
        palette,
        hook::id("notes", "delete"),
        IconName::Trash,
        "Delete".to_owned(),
        "Delete",
        &view.focus.delete,
        act(notes, |notes, _, cx| notes.delete(cx)),
    );
    let header = ui::row(palette)
        .id(hook::id("notes", "header"))
        .test_support()
        .gap(px(space::SM))
        .child(back)
        .child(
            ui::secondary(palette)
                .id(hook::id("notes", "header.line"))
                .test_support()
                .aria_label(line.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .child(line),
        )
        .child(copy)
        .child(delete);
    let title = ui::row(palette).child(div().flex_1().min_w_0().child(ui::field(
        palette,
        hook::id("notes", "name"),
        "Title",
        view.title_input(),
    )));
    let mut rows = vec![header.into_any_element(), title.into_any_element()];
    match open {
        Open::Note { note, segments } => note_rows(palette, notes, note, &segments, &mut rows, cx),
        Open::Meeting {
            meeting,
            notes: minutes,
            speakers,
        } => {
            meeting_rows(palette, notes, &meeting, &mut rows, cx);
            if written {
                let mut export = ui::row(palette)
                    .gap(px(space::SM))
                    .child(ui::title(palette).flex_1().child("Export meeting notes"));
                for (index, (label, format)) in
                    [("Markdown", Format::Markdown), ("TXT", Format::Plain)]
                        .into_iter()
                        .enumerate()
                {
                    export = export.child(ui::button(
                        palette,
                        hook::indexed("notes", "export", index),
                        label,
                        Kind::Plain,
                        Some(&view.focus.export[index]),
                        !view.exporting,
                        act(notes, move |notes, _, cx| notes.export(format, cx)),
                    ));
                }
                rows.push(export.into_any_element());
                if let Some(message) = &view.notice {
                    rows.push(ui::notice_row(
                        palette,
                        hook::id("notes", "saved"),
                        message.clone(),
                        Notice::Info,
                        None,
                    ));
                }
                for (key, label, lines) in [
                    ("summary", "Summary", &minutes.summary),
                    ("actions", "Action items", &minutes.actions),
                    ("decisions", "Decisions", &minutes.decisions),
                ] {
                    if !lines.is_empty() {
                        rows.push(
                            ui::row(palette)
                                .py(px(space::SM))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(space::XXS))
                                        .child(ui::secondary(palette).child(label))
                                        .child(
                                            div()
                                                .id(hook::id("notes", key))
                                                .test_support()
                                                .child(lines.join("\n")),
                                        ),
                                )
                                .into_any_element(),
                        );
                    }
                }
            }
            rows.extend(
                speakers
                    .into_iter()
                    .enumerate()
                    .map(|(index, (who, field))| {
                        let id = hook::indexed("notes", "speaker", index);
                        ui::row(palette)
                            .child(ui::icon(palette, IconName::Mic))
                            .child(ui::text_column().child(ui::title(palette).child(who.label)))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(theme::size::FIELD_WIDTH))
                                    .child(ui::field(palette, id, "Name of this speaker", &field)),
                            )
                            .into_any_element()
                    }),
            );
            rows.extend(
                minutes
                    .turns
                    .iter()
                    .enumerate()
                    .map(|(index, turn)| turn_row(palette, index, turn)),
            );
        }
    }
    rows
}

/// A block of text that wraps.
fn words(palette: Palette, id: gpui_kit::SharedString, text: String) -> AnyElement {
    ui::row(palette)
        .py(px(space::MD))
        .child(
            div()
                .id(id)
                .test_support()
                .aria_label(text.clone())
                .flex_1()
                .min_w_0()
                .child(text),
        )
        .into_any_element()
}

fn note_rows(
    palette: Palette,
    notes: &Entity<Notes>,
    note: Note,
    segments: &[Segment],
    rows: &mut Vec<AnyElement>,
    cx: &App,
) {
    // The things to do have rows of their own below.
    if segments.len() > 1 {
        rows.extend(segments.iter().enumerate().map(|(index, segment)| {
            let time = moment(segment.start_ms);
            let id = hook::indexed("notes", "segment", index);
            timed_row(palette, id, time, segment.text.trim().to_owned())
        }));
    } else if note.kind == NoteKind::Note || note.items.is_empty() {
        // Everything said in a to-do or a reminder is one of its items.
        rows.push(words(palette, hook::id("notes", "body"), note.body));
    }
    let focus = notes.read(cx).item_focus.clone();
    let items = note.items.into_iter().zip(focus).enumerate();
    rows.extend(items.map(|(index, (item, focus))| {
        let (icon, label, tooltip) = if item.done {
            (IconName::SquareCheck, "Done", "Mark as not done")
        } else {
            (IconName::Square, "Not done", "Mark as done")
        };
        let tick = act(notes, move |notes, window, cx| {
            notes.tick(index, window, cx)
        });
        let text = div()
            .id(hook::indexed("notes", "item", index))
            .test_support()
            .aria_label(item.text.clone())
            .flex_1()
            .min_w_0()
            .child(item.text.clone());
        ui::row(palette)
            .child(ui::icon_button(
                palette,
                hook::indexed("notes", "tick", index),
                icon,
                format!("{label}: {}", item.text),
                tooltip,
                &focus,
                tick,
            ))
            .child(if item.done {
                text.text_color(palette.label_tertiary)
            } else {
                text
            })
            .into_any_element()
    }));
}

/// What still has to happen, and the question before a delete.
fn meeting_rows(
    palette: Palette,
    notes: &Entity<Notes>,
    meeting: &Meeting,
    rows: &mut Vec<AnyElement>,
    cx: &App,
) {
    let view = notes.read(cx);
    if view.confirming() {
        let buttons = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(ui::button(
                palette,
                hook::id("notes", "delete.cancel"),
                "Cancel",
                Kind::Plain,
                Some(&view.focus.cancel),
                true,
                act(notes, |notes, _, cx| notes.cancel_delete(cx)),
            ))
            .child(ui::button(
                palette,
                hook::id("notes", "delete.confirm"),
                "Delete",
                Kind::Default,
                Some(&view.focus.confirm),
                true,
                act(notes, |notes, _, cx| notes.delete_meeting(cx)),
            ));
        rows.push(ui::notice_row(
            palette,
            hook::id("notes", "delete.row"),
            "Delete this meeting, its recording and its transcript?".to_owned(),
            Notice::Alert,
            Some(buttons.into_any_element()),
        ));
    }
    if let Some(status) = status_of(view, meeting, cx) {
        let button = status.next.map(|next| {
            let (id, label) = match next {
                Next::Stop => ("stop", "Stop recording"),
                Next::Models => ("models", "Open Models"),
                Next::Retry => ("retry", "Try again"),
            };
            ui::button(
                palette,
                hook::id("notes", id),
                label,
                Kind::Plain,
                Some(&view.focus.next),
                true,
                act(notes, move |notes, _, cx| match next {
                    Next::Stop => notes.record_meeting(cx),
                    Next::Models => cx.emit(OpenModels),
                    Next::Retry => notes.retry(cx),
                }),
            )
            .into_any_element()
        });
        rows.push(ui::notice_row(
            palette,
            hook::id("notes", "status"),
            status.text,
            Notice::status(status.failed),
            button,
        ));
    }
}

fn turn_row(palette: Palette, index: usize, turn: &Turn) -> AnyElement {
    let head = format!("{} \u{b7} {}", turn.speaker, moment(turn.start_ms));
    ui::row(palette)
        .py(px(space::SM))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(space::XXS))
                .child(
                    ui::secondary(palette)
                        .id(hook::indexed("notes", "turn.head", index))
                        .test_support()
                        .aria_label(head.clone())
                        .child(head),
                )
                .child(
                    div()
                        .id(hook::indexed("notes", "turn", index))
                        .test_support()
                        .aria_label(turn.text.clone())
                        .child(turn.text.clone()),
                ),
        )
        .into_any_element()
}

fn timed_row(
    palette: Palette,
    id: gpui_kit::SharedString,
    time: String,
    text: String,
) -> AnyElement {
    ui::row(palette)
        .items_start()
        .child(
            ui::secondary(palette)
                .flex_none()
                .w(px(theme::space::XXL * 2.0))
                .child(time),
        )
        .child(
            div()
                .id(id)
                .test_support()
                .aria_label(text.clone())
                .flex_1()
                .min_w_0()
                .child(text),
        )
        .into_any_element()
}
