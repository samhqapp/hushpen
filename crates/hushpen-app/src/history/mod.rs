//! The History view: a paged, searchable list of every dictation outcome, import, and read
//! aloud, and beside it the reader of one row with Copy, Play, Transcribe again (Read aloud
//! again for a read), Export, Delete, and its Details. The reader follows the newest row until
//! the user picks one.
//!
//! The rows live in the history database. The controller writes them and redoes the engine
//! work; this view reads, searches, and deletes. A delete takes the row out of the database at
//! once and keeps it, with its audio, for the undo window. When the window ends, or the app
//! quits, or the app starts again, the audio file goes too.

pub(crate) mod day;
mod delete;
mod details;
pub mod export;
mod list;
pub use list::{Answer, HEADING_HEIGHT, STRIP_HEIGHT};
pub mod panel;
pub mod playback;
mod reader;
pub mod report;
pub(crate) mod save_dialog;
mod sweep;

use crate::about::{Opener, SystemOpener};
use crate::controller::{Controller, ReprocessState, failure_for};
use crate::hook;
use crate::storage::Storage;
use delete::{Undo, sweep_trash};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Bounds, ClipboardItem, Context, Entity, EventEmitter, FocusHandle,
    Pixels, Point, ScrollHandle, Window,
};
use hushpen_store::history::{self, Cursor, Row};
use hushpen_store::suggestion::Suggestion;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Rows in one page.
pub const PAGE: usize = 50;
/// The height of one list row. Every row has this height, so the list can leave out the rows
/// that are far from the screen and stand in for them with space.
pub const ROW_HEIGHT: f32 = 44.0;
/// How long a deleted transcript can come back.
pub const UNDO_WINDOW: Duration = Duration::from_secs(8);
/// How long the copy button says Copied.
const COPIED_FOR: Duration = Duration::from_millis(1_200);
/// The version of the text the reader shows first. See [`reader::versions`].
const FINAL: &str = "final";

pub struct Focus {
    pub clear: FocusHandle,
    pub clear_confirm: FocusHandle,
    pub clear_cancel: FocusHandle,
    pub undo: FocusHandle,
    pub more: FocusHandle,
    pub play: FocusHandle,
    pub seek: FocusHandle,
    pub copy: FocusHandle,
    pub undo_cleanup: FocusHandle,
    pub version: FocusHandle,
    pub reprocess: FocusHandle,
    pub read_again: FocusHandle,
    pub delete: FocusHandle,
    pub select: FocusHandle,
    pub select_all: FocusHandle,
    pub export: FocusHandle,
    /// One for each of `Format::ALL`.
    pub export_format: [FocusHandle; 4],
}

pub struct History {
    storage: Rc<Storage>,
    controller: Entity<Controller>,
    search: Entity<InputState>,
    query: String,
    rows: Vec<Row>,
    next: Option<Cursor>,
    total: i64,
    search_ms: f64,
    /// For each row, whether it is the first of its day.
    headings: Vec<bool>,
    /// The row in the reader.
    detail: Option<Row>,
    /// The user opened that row. Until then the reader follows the newest one.
    picked: bool,
    /// The timed pieces of the open row, for the reader of an import.
    detail_segments: Vec<history::Segment>,
    /// The key of the text the reader shows. See [`reader::versions`].
    version: &'static str,
    /// The row whose copy button says Copied.
    copied: Option<String>,
    copy_generation: u64,
    /// The timing report while its sheet is open.
    report: Option<report::Report>,
    undo: Option<Undo>,
    undo_generation: u64,
    undo_window: Duration,
    confirm_clear: bool,
    message: Option<String>,
    /// What the last action did, in a neutral line. A problem goes in `message`.
    notice: Option<String>,
    /// Rows are chosen with a click instead of opened.
    selecting: bool,
    selection: Vec<String>,
    /// The format row of the reader.
    export_menu: bool,
    export_busy: bool,
    export_dir: Option<PathBuf>,
    last_export: Option<export::Exported>,
    seen_revision: u64,
    /// The scroll positions of the list and of the reader.
    scroll: ScrollHandle,
    reader_scroll: ScrollHandle,
    /// The scroll range at the time the next page was last asked for.
    asked_at: Cell<f32>,
    playback: Option<playback::Playback>,
    tick_generation: u64,
    /// Where the seek bar was drawn, so a click can tell how far along it landed.
    pub(crate) seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Tests play without a sound device.
    silent_playback: bool,
    /// Opens the new GitHub issue of a timing report. A test watches it.
    opener: Rc<dyn Opener>,
    pub(crate) focus: Focus,
    report_focus: report::ReportFocus,
    pub(crate) row_focus: Vec<FocusHandle>,
    /// Open suggestions by transcript id, each with the focus of its Add, Never, and ✕.
    suggestions: HashMap<String, Vec<Strip>>,
}

/// One open suggestion under a row, as the list draws it.
#[derive(Clone)]
pub struct Strip {
    pub suggestion: Suggestion,
    pub focus: [FocusHandle; 3],
}

/// What History asks of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryRequest {
    /// Meetings are edited and deleted in Notes.
    OpenMeeting(String),
    /// Read this text aloud again in the Manual view.
    ReadAloud(String),
}

impl EventEmitter<HistoryRequest> for History {}

impl History {
    pub fn new(
        storage: Rc<Storage>,
        controller: Entity<Controller>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search transcripts"));
        cx.subscribe_in(&search, window, |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                this.set_query(value, cx);
            }
        })
        .detach();
        cx.observe(&controller, |this, _, cx| this.follow_controller(cx))
            .detach();
        let handle = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
        let focus = Focus {
            clear: handle(cx),
            clear_confirm: handle(cx),
            clear_cancel: handle(cx),
            undo: handle(cx),
            more: handle(cx),
            play: handle(cx),
            seek: handle(cx),
            copy: handle(cx),
            undo_cleanup: handle(cx),
            version: handle(cx),
            reprocess: handle(cx),
            read_again: handle(cx),
            delete: handle(cx),
            select: handle(cx),
            select_all: handle(cx),
            export: handle(cx),
            export_format: std::array::from_fn(|_| handle(cx)),
        };
        sweep_trash(&storage);
        let seen_revision = controller.read(cx).history_revision();
        let mut view = Self {
            storage,
            controller,
            search,
            query: String::new(),
            rows: Vec::new(),
            next: None,
            total: 0,
            search_ms: 0.0,
            headings: Vec::new(),
            detail: None,
            picked: false,
            detail_segments: Vec::new(),
            version: FINAL,
            copied: None,
            copy_generation: 0,
            report: None,
            undo: None,
            undo_generation: 0,
            undo_window: UNDO_WINDOW,
            confirm_clear: false,
            message: None,
            notice: None,
            selecting: false,
            selection: Vec::new(),
            export_menu: false,
            export_busy: false,
            export_dir: None,
            last_export: None,
            seen_revision,
            scroll: ScrollHandle::new(),
            reader_scroll: ScrollHandle::new(),
            asked_at: Cell::new(0.0),
            playback: None,
            tick_generation: 0,
            seek_bounds: Rc::new(Cell::new(Bounds::default())),
            silent_playback: cfg!(test),
            opener: Rc::new(SystemOpener),
            focus,
            report_focus: report::ReportFocus::new(cx),
            row_focus: Vec::new(),
            suggestions: HashMap::new(),
        };
        view.reload(cx);
        view.start_sweeps(cx);
        view
    }

    #[cfg(test)]
    fn set_undo_window(&mut self, window: Duration) {
        self.undo_window = window;
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn has_more(&self) -> bool {
        self.next.is_some()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn total(&self) -> i64 {
        self.total
    }

    pub fn detail(&self) -> Option<&Row> {
        self.detail.as_ref()
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub fn confirming_clear(&self) -> bool {
        self.confirm_clear
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn search_input(&self) -> &Entity<InputState> {
        &self.search
    }

    pub fn storage(&self) -> &Rc<Storage> {
        &self.storage
    }

    pub fn controller(&self) -> &Entity<Controller> {
        &self.controller
    }

    pub fn audio_available(&self, row: &Row, cx: &App) -> bool {
        self.controller.read(cx).audio_file(row).is_some()
    }

    /// What a reprocess of this row is doing now, for the detail view.
    pub fn reprocess_state(&self, id: &str, cx: &App) -> Option<ReprocessState> {
        self.controller
            .read(cx)
            .reprocess_state()
            .filter(|(owner, _)| owner == id)
            .map(|(_, state)| state.clone())
    }

    fn follow_controller(&mut self, cx: &mut Context<Self>) {
        let revision = self.controller.read(cx).history_revision();
        if revision != self.seen_revision {
            self.seen_revision = revision;
            self.reload(cx);
        } else {
            cx.notify();
        }
    }

    pub fn open(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self
            .rows
            .iter()
            .any(|row| row.id == id && row.kind == "meeting")
        {
            cx.emit(HistoryRequest::OpenMeeting(id.to_owned()));
            return Ok(());
        }
        let row = history::get(&self.storage.database, id)
            .map_err(|error| error.to_string())?
            .ok_or("That transcript is no longer in the history.")?;
        self.show(Some(row));
        self.picked = true;
        if let Some(index) = self.rows.iter().position(|row| row.id == id) {
            self.reveal_row(index);
        }
        self.message = None;
        self.notice = None;
        self.confirm_clear = false;
        cx.notify();
        Ok(())
    }

    /// Puts `row` in the reader. Another row starts at its top, with its final text.
    fn show(&mut self, row: Option<Row>) {
        let id = |row: &Option<Row>| row.as_ref().map(|row| row.id.clone());
        if id(&self.detail) != id(&row) {
            self.playback = None;
            self.export_menu = false;
            self.version = FINAL;
            self.reader_scroll.set_offset(Point::default());
        }
        self.detail_segments = self.segments_of(row.as_ref());
        self.detail = row;
    }

    /// The keyboard moved to the row at `index`: the reader opens it. A meeting waits for
    /// Enter, since it opens in Notes, and so does the choice of a row for an export.
    pub(super) fn follow_focus(&mut self, index: usize, cx: &mut Context<Self>) {
        let row = self.rows.get(index).filter(|row| row.kind != "meeting");
        if let Some(id) = row.map(|row| row.id.clone())
            && !self.selecting
        {
            let _ = self.open(&id, cx);
        }
    }

    /// Lets go of the picked row: the reader shows the newest one again.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.playback = None;
        self.picked = false;
        self.settle_reader();
        cx.notify();
    }

    /// Reads the open row again, and finds another one when it is gone, when a search leaves it
    /// out, or when a newer one came and the user picked none.
    fn settle_reader(&mut self) {
        let playing = self.playback.is_some();
        let open = self.detail.as_ref().filter(|open| {
            (self.picked || playing)
                && (self.query.is_empty() || self.rows.iter().any(|row| row.id == open.id))
        });
        let open = open.and_then(|open| {
            history::get(&self.storage.database, &open.id)
                .ok()
                .flatten()
        });
        let row = open.or_else(|| {
            self.picked = false;
            self.rows.iter().find(|row| row.kind != "meeting").cloned()
        });
        self.show(row);
    }

    /// Shows another text of the open row, such as the words before the cleanup.
    pub(super) fn show_version(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.version = key;
        self.picked = true;
        cx.notify();
    }

    /// Copy in the reader: the text it shows. The button says so for a moment.
    pub(super) fn copy_shown(&mut self, id: &str, cx: &mut Context<Self>) {
        let versions = self.detail.as_ref().map(reader::versions);
        let shown = versions
            .iter()
            .flatten()
            .find(|version| version.key == self.version && version.key != FINAL);
        let done = match shown {
            Some(version) => {
                self.copy_text(version.text.clone(), "copied-original", cx);
                true
            }
            None => self.copy(Some(id), cx).is_ok(),
        };
        if !done {
            return;
        }
        self.copied = Some(id.to_owned());
        self.copy_generation += 1;
        let generation = self.copy_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |me, cx| {
                if me.copy_generation == generation {
                    me.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn row(&self, id: Option<&str>) -> Result<Row, String> {
        let id = id
            .or(self.detail.as_ref().map(|row| row.id.as_str()))
            .ok_or("Open a transcript first.")?;
        history::get(&self.storage.database, id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "That transcript is no longer in the history.".to_owned())
    }

    fn text_of(row: &Row) -> Result<String, String> {
        [&row.final_text, &row.rule_text, &row.raw_text]
            .into_iter()
            .flatten()
            .find(|text| !text.is_empty())
            .cloned()
            .ok_or_else(|| "This transcript has no text.".to_owned())
    }

    fn refuse(&mut self, message: String, cx: &mut Context<Self>) -> Result<(), String> {
        self.message = Some(message.clone());
        hook::record_event("history", "refused");
        cx.notify();
        Err(message)
    }

    pub fn copy(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let text = if let Some(id) =
            id.filter(|id| self.rows.iter().any(|r| r.id == *id && r.kind == "meeting"))
        {
            export::meeting_item(&self.storage.database, id)
                .map_err(|error| error.to_string())?
                .and_then(|item| item.final_text)
                .ok_or_else(|| "This meeting has no text.".to_owned())
        } else {
            self.row(id).and_then(|row| Self::text_of(&row))
        };
        match text {
            Ok(text) => {
                self.copy_text(text, "copied", cx);
                Ok(())
            }
            Err(message) => self.refuse(message, cx),
        }
    }

    /// Copies the text from before the AI cleanup: the rule text, or the raw text when the
    /// rules changed nothing. This is the way to the original words for a row that went into
    /// a terminal, where the bar offers no undo.
    pub fn copy_original(
        &mut self,
        id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let text = self.row(id).and_then(|row| Self::original_of(&row));
        match text {
            Ok(text) => {
                self.copy_text(text, "copied-original", cx);
                Ok(())
            }
            Err(message) => self.refuse(message, cx),
        }
    }

    fn copy_text(&mut self, text: String, event: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.message = None;
        hook::record_event("history", event);
        cx.notify();
    }

    pub(crate) fn original_of(row: &Row) -> Result<String, String> {
        if row.llm_text.is_none() {
            return Err(
                "AI cleanup did not change this transcript, so there is no original text to copy."
                    .to_owned(),
            );
        }
        [&row.rule_text, &row.raw_text]
            .into_iter()
            .flatten()
            .find(|text| !text.is_empty())
            .cloned()
            .ok_or_else(|| "This transcript has no original text.".to_owned())
    }

    /// Makes the rule text the final text of a row whose AI text was used. No key and no
    /// paste goes to another app: this only changes what History and Paste last hold.
    pub fn undo_cleanup(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let row = match self.row(id) {
            Ok(row) => row,
            Err(message) => return self.refuse(message, cx),
        };
        match history::undo_cleanup(&self.storage.database, &row.id) {
            Ok(Some(text)) => {
                self.message = None;
                self.controller.update(cx, |controller, cx| {
                    controller.cleanup_undone(&row.id, text, cx)
                });
                self.reload(cx);
                Ok(())
            }
            Ok(None) => self.refuse(
                "The AI cleanup of this transcript cannot be undone.".into(),
                cx,
            ),
            Err(error) => self.refuse(format!("The cleanup could not be undone: {error}"), cx),
        }
    }

    pub fn reprocess(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let started = self.row(id).and_then(|row| {
            self.controller
                .update(cx, |controller, cx| controller.reprocess(&row.id, cx))
        });
        match started {
            Ok(()) => {
                self.picked = true;
                self.message = None;
                cx.notify();
                Ok(())
            }
            Err(message) => self.refuse(message, cx),
        }
    }

    /// Reads the text of a read aloud row again in the Manual view, with the voice that is
    /// chosen there now.
    pub fn read_again(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let text = self.row(id).and_then(|row| {
            if panel::is_read(&row) {
                Self::text_of(&row)
            } else {
                Err("Only a read aloud can be read again.".to_owned())
            }
        });
        match text {
            Ok(text) => {
                self.message = None;
                hook::record_event("history", "read-again");
                cx.emit(HistoryRequest::ReadAloud(text));
                cx.notify();
                Ok(())
            }
            Err(message) => self.refuse(message, cx),
        }
    }

    pub fn state_json(&self, cx: &App) -> Value {
        let reprocess = self
            .controller
            .read(cx)
            .reprocess_state()
            .map(|(id, state)| {
                let (name, message) = match state {
                    ReprocessState::Running => ("running", None),
                    ReprocessState::Failed(message) => ("failed", Some(message.as_str())),
                };
                json!({"id": id, "state": name, "message": message})
            });
        json!({
            "count": self.rows.len(),
            "total": self.total,
            "query": self.query,
            "search_ms": (self.search_ms * 100.0).round() / 100.0,
            "has_more": self.next.is_some(),
            "drawn": [self.window_rows().start, self.window_rows().end],
            "rows": self.rows.iter().map(|row| json!({
                "id": row.id,
                "created_at": row.created_at,
                "status": row.status,
                "title": (row.kind != "meeting").then(|| panel::title(row)),
                "kind": row.kind,
                "source_name": row.source_name,
                "meta": panel::meta(row),
                "insert_outcome": row.insert_outcome,
                "audio_removed": row.audio_removed_at.is_some(),
                "selected": self.is_selected(&row.id),
            })).collect::<Vec<_>>(),
            "detail": self.detail.as_ref().map(|row| json!({
                "id": row.id,
                "kind": row.kind,
                "source_name": row.source_name,
                "segments": self.detail_segments.iter().map(|segment| json!({
                    "start_ms": segment.start_ms,
                    "end_ms": segment.end_ms,
                    "text": segment.text,
                })).collect::<Vec<_>>(),
                "status": row.status,
                "error_code": row.error_code,
                "raw_text": row.raw_text,
                "rule_text": row.rule_text,
                "llm_text": row.llm_text,
                "llm_outcome": row.llm_outcome,
                "final_text": row.final_text,
                "target_app": row.target_app,
                "duration_ms": row.duration_ms,
                "model_id": row.model_id,
                "language": row.language_detected.as_ref().or(row.language_requested.as_ref()),
                "insert_outcome": row.insert_outcome,
                "audio": self.audio_available(row, cx),
                "audio_removed_at": row.audio_removed_at,
                "audio_note": panel::audio_note(row, self.audio_available(row, cx)),
            })),
            "playback": self.playback_json(),
            "last": history::newest(&self.storage.database).ok().flatten().map(|row| json!({
                "id": row.id,
                "status": row.status,
                "error_code": row.error_code,
                "insert_outcome": row.insert_outcome,
                "prompt": row.prompt,
                "raw_text": row.raw_text,
                "rule_text": row.rule_text,
                "llm_text": row.llm_text,
                "llm_outcome": row.llm_outcome,
                "final_text": row.final_text,
            })),
            "undo": self.undo.as_ref().map(|undo| json!({"id": undo.stored.row.id})),
            "confirm_clear": self.confirm_clear,
            "message": self.message,
            "notice": self.notice,
            "selecting": self.selecting,
            "selection": self.selection,
            "export_menu": self.export_menu,
            "export_busy": self.export_busy,
            "export": self.last_export.as_ref().map(export::Exported::json),
            "reprocess": reprocess,
            "read_only": self.storage.database.read_only(),
        })
    }

    /// The message that explains a failed run, for rows that show it.
    pub fn failure_message(code: &str) -> &'static str {
        failure_for(code).1
    }
}

#[cfg(test)]
mod tests;
