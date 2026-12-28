//! The Notes view: the voice notes and the recorded meetings in one list, newest first, with a
//! search over both, and the detail view of each.
//!
//! The controller makes the notes and the meeting service the meetings; this view reads, ticks,
//! renames, copies, and deletes them. A deleted note can come back for a few seconds. A deleted
//! meeting takes its sound with it, so the view asks first.

pub mod panel;

use crate::controller::Controller;
use crate::history::UNDO_WINDOW;
use crate::hook;
use crate::meetings::Meetings;
use crate::storage::Storage;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Window,
};
use hushpen_core::flow_bar::clock;
use hushpen_core::meeting::notes::{Format, Notes as MeetingNotes};
use hushpen_store::history::{Segment, now_ms};
use hushpen_store::meeting::{self, Meeting, Speaker};
use hushpen_store::note::{self, Note, Stored};
use serde_json::{Value, json};
use std::rc::Rc;

/// Asks the window for Models, where the speech model is downloaded.
pub struct OpenModels;

impl EventEmitter<OpenModels> for Notes {}

/// The most notes in the list. The search finds the older ones.
const MOST: usize = 200;

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Note(Note),
    Meeting(Meeting),
}

impl Entry {
    pub fn id(&self) -> &str {
        match self {
            Entry::Note(note) => &note.id,
            Entry::Meeting(meeting) => &meeting.id,
        }
    }

    fn at(&self) -> i64 {
        match self {
            Entry::Note(note) => note.created_at,
            Entry::Meeting(meeting) => meeting.started_at,
        }
    }
}

/// What the detail view shows.
#[derive(Clone)]
pub enum Open {
    Note {
        note: Note,
        segments: Vec<Segment>,
    },
    Meeting {
        meeting: Meeting,
        notes: Rc<MeetingNotes>,
        /// Each with the field of its name.
        speakers: Vec<(Speaker, Entity<InputState>)>,
    },
}

impl Open {
    fn title(&self) -> &str {
        match self {
            Self::Note { note, .. } => &note.title,
            Self::Meeting { meeting, .. } => &meeting.title,
        }
    }
}

pub struct Focus {
    pub note: FocusHandle,
    pub meeting: FocusHandle,
    pub undo: FocusHandle,
    pub back: FocusHandle,
    pub copy: FocusHandle,
    pub export: [FocusHandle; 2],
    pub delete: FocusHandle,
    /// The button beside what an open meeting waits for, or beside the problem over the list.
    pub next: FocusHandle,
    pub confirm: FocusHandle,
    pub cancel: FocusHandle,
}

pub struct Notes {
    window: gpui_kit::AnyWindowHandle,
    storage: Rc<Storage>,
    controller: Entity<Controller>,
    meetings: Entity<Meetings>,
    search: Entity<InputState>,
    title: Entity<InputState>,
    entries: Vec<Entry>,
    open: Option<Open>,
    undo: Option<Stored>,
    undo_generation: u64,
    /// The open meeting is about to be deleted.
    confirming: bool,
    exporting: bool,
    notice: Option<String>,
    message: Option<String>,
    /// The revisions of the notes and the meetings the list was read at.
    seen: (u64, u64),
    pub(crate) focus: Focus,
    pub(crate) row_focus: Vec<FocusHandle>,
    pub(crate) item_focus: Vec<FocusHandle>,
}

impl Notes {
    pub fn new(
        storage: Rc<Storage>,
        controller: Entity<Controller>,
        meetings: Entity<Meetings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search notes"));
        cx.subscribe_in(&search, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.reload(cx);
            }
        })
        .detach();
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        cx.subscribe_in(&title, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.save_title(window, cx);
            }
        })
        .detach();
        cx.observe_in(&controller, window, |this, _, window, cx| {
            this.follow(window, cx)
        })
        .detach();
        cx.observe_in(&meetings, window, |this, _, window, cx| {
            this.follow(window, cx)
        })
        .detach();
        let handle = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
        let focus = Focus {
            note: handle(cx),
            meeting: handle(cx),
            undo: handle(cx),
            back: handle(cx),
            copy: handle(cx),
            export: [handle(cx), handle(cx)],
            delete: handle(cx),
            next: handle(cx),
            confirm: handle(cx),
            cancel: handle(cx),
        };
        let mut view = Self {
            window: window.window_handle(),
            storage,
            controller,
            meetings,
            search,
            title,
            entries: Vec::new(),
            open: None,
            undo: None,
            undo_generation: 0,
            confirming: false,
            exporting: false,
            notice: None,
            message: None,
            seen: (0, 0),
            focus,
            row_focus: Vec::new(),
            item_focus: Vec::new(),
        };
        view.seen = view.revisions(cx);
        view.reload(cx);
        view
    }

    fn revisions(&self, cx: &App) -> (u64, u64) {
        (
            self.controller.read(cx).notes_revision(),
            self.meetings.read(cx).revision(),
        )
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.revisions(cx);
        if now != self.seen {
            self.seen = now;
            self.reload(cx);
            if let Some(id) = self.open_id() {
                // A sync or transcription can change the title while this page is open.
                // Keep any edit that has not been saved yet.
                let refresh_title = self
                    .open
                    .as_ref()
                    .is_some_and(|open| self.title.read(cx).value().as_ref() == open.title());
                self.read_open(&id, window, cx);
                if refresh_title
                    && let Some(open) = &self.open
                    && self.title.read(cx).value().as_ref() != open.title()
                {
                    self.title.update(cx, |input, cx| {
                        input.set_value(open.title().to_owned(), window, cx)
                    });
                }
            }
        }
        // The buttons follow the dictation and the recording.
        cx.notify();
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn open(&self) -> Option<&Open> {
        self.open.as_ref()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub fn confirming(&self) -> bool {
        self.confirming
    }

    pub fn search_input(&self) -> &Entity<InputState> {
        &self.search
    }

    pub fn title_input(&self) -> &Entity<InputState> {
        &self.title
    }

    fn open_id(&self) -> Option<String> {
        Some(match self.open.as_ref()? {
            Open::Note { note, .. } => note.id.clone(),
            Open::Meeting { meeting, .. } => meeting.id.clone(),
        })
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        let db = &self.storage.database;
        let notes = note::list(db, &query, MOST);
        // A tag is a tag of a note.
        let meetings = if query.trim().starts_with('#') {
            Ok(Vec::new())
        } else {
            meeting::search(db, &query)
        };
        match (notes, meetings) {
            (Ok(notes), Ok(meetings)) => {
                let meetings = meetings.into_iter().map(Entry::Meeting);
                self.entries = notes.into_iter().map(Entry::Note).chain(meetings).collect();
                self.entries
                    .sort_by_key(|entry| std::cmp::Reverse(entry.at()));
            }
            (Err(error), _) | (_, Err(error)) => self.message = Some(error.to_string()),
        }
        grow(&mut self.row_focus, self.entries.len(), cx);
        cx.notify();
    }

    /// Opens the detail view of a note or a meeting.
    pub fn show(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        self.confirming = false;
        self.message = None;
        self.read_open(id, window, cx);
        if let Some(open) = &self.open {
            self.title.update(cx, |input, cx| {
                input.set_value(open.title().to_owned(), window, cx)
            });
        }
    }

    pub(crate) fn from_history(notes: &Entity<Self>, id: &str, cx: &mut App) {
        let main = crate::main_window::handle(cx).unwrap_or(notes.read(cx).window);
        let _ = main.update(cx, |_, window, cx| {
            notes.update(cx, |notes, cx| notes.show(id, window, cx))
        });
    }

    fn read_open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let db = &self.storage.database;
        let read = || -> hushpen_store::Result<_> {
            if let Some(note) = note::get(db, id)? {
                let segments = note::segments(db, id)?;
                return Ok(Some((Some((note, segments)), None)));
            }
            let Some(meeting) = meeting::get(db, id)? else {
                return Ok(None);
            };
            let (turns, speakers) = (meeting::turns(db, id)?, meeting::speakers(db, id)?);
            Ok(Some((None, Some((meeting, turns, speakers)))))
        };
        self.open = match read() {
            Ok(Some((Some((note, segments)), _))) => {
                grow(&mut self.item_focus, note.items.len(), cx);
                Some(Open::Note { note, segments })
            }
            Ok(Some((_, Some((meeting, turns, speakers))))) => {
                let notes = Rc::new(crate::meetings::notes_for(&meeting, turns, &speakers));
                let speakers = speakers
                    .into_iter()
                    .map(|speaker| {
                        let field = self.name_field(&speaker, window, cx);
                        (speaker, field)
                    })
                    .collect();
                Some(Open::Meeting {
                    meeting,
                    notes,
                    speakers,
                })
            }
            Ok(_) => None,
            Err(error) => {
                self.message = Some(error.to_string());
                None
            }
        };
        cx.notify();
    }

    /// The field of a speaker's name. The label they had is the placeholder, so an empty field
    /// still says who it is.
    fn name_field(
        &self,
        speaker: &Speaker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let number = speaker.speaker;
        // A field the user types in stays when the meeting is read again.
        if let Some(Open::Meeting { speakers, .. }) = &self.open
            && let Some((known, field)) = speakers.iter().find(|(s, _)| s.speaker == number)
            && known == speaker
        {
            return field.clone();
        }
        let (label, name) = (speaker.label.clone(), speaker.name.clone());
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(label)
                .default_value(name.unwrap_or_default())
        });
        cx.subscribe_in(
            &field,
            window,
            move |this, field, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let name = field.read(cx).value().to_string();
                    this.name_speaker(number, &name, window, cx);
                }
            },
        )
        .detach();
        field
    }

    /// Two speakers with one name become one.
    pub fn name_speaker(
        &mut self,
        number: i64,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Open::Meeting {
            meeting, speakers, ..
        }) = &self.open
        else {
            return;
        };
        let known = speakers.iter().find(|(s, _)| s.speaker == number);
        let same = |s: &Speaker| s.name.as_deref().unwrap_or_default() == name.trim();
        if known.is_none_or(|(speaker, _)| same(speaker)) {
            return;
        }
        let id = meeting.id.clone();
        match meeting::name_speaker(&self.storage.database, &id, number, name) {
            Ok(()) => {
                self.controller
                    .update(cx, |controller, cx| controller.history_changed(cx));
                hook::record_event("notes", "speaker-named");
            }
            Err(error) => self.message = Some(error.to_string()),
        }
        self.read_open(&id, window, cx);
    }

    /// Goes back to the list.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.open = None;
        self.confirming = false;
        self.message = None;
        cx.notify();
    }

    fn save_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().to_string();
        let db = &self.storage.database;
        let (id, saved) = match &self.open {
            Some(Open::Note { note, .. }) if note.title != title => (
                note.id.clone(),
                note::rename(db, &note.id, &title, now_ms()),
            ),
            Some(Open::Meeting { meeting, .. }) if meeting.title != title => {
                (meeting.id.clone(), meeting::rename(db, &meeting.id, &title))
            }
            _ => return,
        };
        self.reload(cx);
        // An empty title falls back to the one before, or to the first words.
        self.show(&id, window, cx);
        if let Err(error) = saved {
            self.message = Some(error.to_string());
        } else if matches!(self.open, Some(Open::Meeting { .. })) {
            self.controller
                .update(cx, |controller, cx| controller.history_changed(cx));
        } else {
            self.note_changed(cx);
        }
    }

    pub fn tick(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open::Note { note, .. }) = &self.open else {
            return;
        };
        let Some(item) = note.items.get(position) else {
            return;
        };
        let (id, done) = (note.id.clone(), !item.done);
        let db = &self.storage.database;
        if let Err(error) = note::set_done(db, &id, position, done, now_ms()) {
            self.message = Some(error.to_string());
        } else {
            self.note_changed(cx);
        }
        self.reload(cx);
        self.read_open(&id, window, cx);
    }

    /// The text of the open note or meeting on the clipboard.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.open.as_ref().map(text_of) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        hook::record_event("notes", "copied");
    }

    fn export(&mut self, format: Format, cx: &mut Context<Self>) {
        use crate::history::{export, save_dialog};
        let Some(Open::Meeting { notes, meeting, .. }) = &self.open else {
            return;
        };
        if self.exporting || notes.turns.is_empty() {
            return;
        }
        let id = meeting.id.clone();
        let extension = match format {
            Format::Plain => "txt",
            Format::Markdown => "md",
        };
        let name = format!("hushpen-meeting-{}.{extension}", meeting.started_at);
        let content = notes.render(format);
        self.exporting = true;
        self.message = None;
        self.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = save_dialog::choose(
                cx,
                "Export meeting notes",
                export::default_directory(),
                name,
            )
            .await
            .and_then(|path| {
                path.map(|path| export::write_export(path, extension, &content))
                    .transpose()
            });
            let _ = this.update(cx, |me, cx| {
                me.exporting = false;
                if me.open_id().as_ref() == Some(&id) {
                    match result {
                        Ok(Some(path)) => {
                            me.notice = Some(format!("Saved to {}.", export::shown_path(&path)))
                        }
                        Ok(None) => {}
                        Err(message) => me.message = Some(message),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Deletes the open note, or asks about the open meeting.
    pub fn delete(&mut self, cx: &mut Context<Self>) {
        match &self.open {
            Some(Open::Note { note, .. }) => {
                match note::delete(&self.storage.database, &note.id) {
                    Ok(stored) => {
                        if stored.is_some() {
                            self.note_changed(cx);
                        }
                        self.offer_undo(stored, cx);
                    }
                    Err(error) => {
                        self.message = Some(error.to_string());
                        cx.notify();
                        return;
                    }
                }
                hook::record_event("notes", "deleted");
                self.close(cx);
                self.reload(cx);
            }
            Some(Open::Meeting { .. }) => {
                self.confirming = true;
                cx.notify();
            }
            None => {}
        }
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.confirming = false;
        cx.notify();
    }

    pub fn delete_meeting(&mut self, cx: &mut Context<Self>) {
        let Some(Open::Meeting { meeting, .. }) = &self.open else {
            return;
        };
        let id = meeting.id.clone();
        self.confirming = false;
        match self
            .meetings
            .update(cx, |meetings, cx| meetings.delete(&id, cx))
        {
            Ok(()) => {
                self.close(cx);
                self.reload(cx);
            }
            Err(message) => {
                self.message = Some(message);
                cx.notify();
            }
        }
    }

    fn offer_undo(&mut self, stored: Option<Stored>, cx: &mut Context<Self>) {
        self.undo = stored;
        self.undo_generation += 1;
        let generation = self.undo_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_WINDOW).await;
            let _ = this.update(cx, |me, cx| {
                if me.undo_generation == generation {
                    me.undo = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(stored) = self.undo.take() else {
            return;
        };
        if let Err(error) = note::restore(&self.storage.database, &stored) {
            self.message = Some(error.to_string());
        } else {
            self.note_changed(cx);
        }
        self.reload(cx);
    }

    fn note_changed(&self, cx: &mut Context<Self>) {
        self.controller
            .update(cx, |controller, cx| controller.notes_changed(cx));
    }

    /// Starts a recording that becomes a note, or ends it.
    pub fn record_note(&mut self, cx: &mut Context<Self>) {
        let started = self
            .controller
            .update(cx, |controller, cx| controller.record_note(cx));
        self.message = started.err().map(|refused| plain(&refused).to_owned());
        cx.notify();
    }

    pub fn record_meeting(&mut self, cx: &mut Context<Self>) {
        self.meetings.update(cx, |meetings, cx| meetings.toggle(cx));
    }

    /// Whether a dictation can become a note by its first words.
    fn detects(&self) -> bool {
        let stored = self.storage.settings.get(crate::controller::NOTES_SETTING);
        stored.is_none_or(|level| level.as_str() != Some("off"))
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.open_id() else { return };
        let retried = self
            .meetings
            .update(cx, |meetings, cx| meetings.retry(&id, cx));
        self.message = retried.err();
        cx.notify();
    }

    /// `hookctl state` section `notes`. Counts only, no words.
    pub fn state_json(&self) -> Value {
        json!({
            "entries": self.entries.len(),
            "open": self.open.as_ref().map(|open| match open {
                Open::Note { .. } => "note",
                Open::Meeting { .. } => "meeting",
            }),
            "undo": self.can_undo(),
            "message": self.message,
        })
    }
}

/// What a refusal says, without the code in front of it, which is for the log and the hook.
fn plain(refused: &str) -> &str {
    let is_code = |c: char| c.is_ascii_uppercase() || c == '_';
    match refused.split_once(": ") {
        Some((code, message)) if code.chars().all(is_code) => message,
        _ => refused,
    }
}

fn grow(handles: &mut Vec<FocusHandle>, count: usize, cx: &mut Context<Notes>) {
    while handles.len() < count {
        handles.push(cx.focus_handle().tab_stop(true));
    }
}

/// "4:07" of a time in a recording.
pub(super) fn moment(ms: i64) -> String {
    clock(u32::try_from(ms.max(0) / 1_000).unwrap_or(u32::MAX))
}

/// What Copy gives: the words of a note, or a meeting with a line for each turn.
fn text_of(open: &Open) -> String {
    match open {
        Open::Note { note, .. } => note.body.clone(),
        Open::Meeting { notes, .. } => notes.render(Format::Plain),
    }
}

#[cfg(test)]
mod tests;
