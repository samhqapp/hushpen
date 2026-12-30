//! Voice notes in the pipeline. A dictation that starts with a clear command, such as "Take a
//! note", is saved instead of typed, and the flow bar offers to type it after all. One that only
//! sounds like a note is typed, and the bar offers to keep it as one too. When anything here
//! fails, the words are typed: a note never costs a dictation.

use super::runs::lock;
use super::{CancelToken, Controller, InsertSupport};
use crate::ai_cleanup::{Attempt, Progress};
use crate::hook;
use gpui_kit::Context;
use hushpen_core::dictation::{AppEvent, State};
use hushpen_core::error::HISTORY_WRITE_FAILED;
use hushpen_core::flow_bar::Ask;
use hushpen_core::notes::intent::{Capture, QUESTION, Verdict, has_commands};
use hushpen_core::notes::{self, Decision, Kind, Sensitivity, classify, structure};
use hushpen_store::{history, note};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const DETECT_SETTING: &str = "notes.detect";

/// How long the bar says that a note was saved, with the way back.
pub(super) const SAVED_MS: u64 = 8_000;
/// How long it asks to keep typed words as a note.
pub(super) const KEEP_MS: u64 = 8_000;
/// How long that question waits for the model. After it, the bar asks without an answer.
pub(super) const CHECK_MS: u64 = 2_000;
/// How late a reminder may be.
const REMINDER_LOOK: Duration = Duration::from_secs(15);

/// The time the words ask for, as Unix milliseconds. The words speak of the wall clock of
/// this computer.
fn remind_at(spoken: &str, now_ms: i64) -> Option<i64> {
    use hushpen_platform::local_time::utc_offset_seconds;
    let now = now_ms.div_euclid(1000);
    let wall = now + utc_offset_seconds(now);
    let asked = notes::when::when(spoken, wall)?;
    // The offset of the asked day, so a change of daylight saving in between counts.
    let offset = utc_offset_seconds(asked - utc_offset_seconds(now));
    Some((asked - offset) * 1000)
}

/// What the notes add to one session.
#[derive(Default)]
pub(super) struct Part {
    /// It was started on the Notes page, so it is a note whatever it says.
    pub asked: bool,
    /// The note it becomes in place of the typed text.
    pub capture: Option<Capture>,
    /// The note it might have been.
    pub unsure: Option<Capture>,
    /// The saved note, until its history row is known.
    pub saved: Option<String>,
}

/// What the flow bar says about the newest note.
pub(super) struct Offer {
    what: What,
    since: u64,
}

enum What {
    /// The words were typed. This is the note they would make.
    Keep {
        capture: Capture,
        spoken: String,
        row: String,
        check: Option<Check>,
    },
    Saved {
        id: String,
        /// The words to type instead, and the row they belong to. `None` when they were typed.
        instead: Option<(String, Option<String>)>,
    },
}

/// A model that looks at words the rules are not sure of. It can only take the question away: a
/// slow, failed, or unclear answer leaves it. It never saves a note.
struct Check {
    token: Arc<CancelToken>,
    /// Set when the model is done, with what it said.
    answer: Arc<OnceLock<Option<Verdict>>>,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.token.cancel();
    }
}

impl Controller {
    /// Asks the model of AI cleanup, when it is on and follows instructions.
    fn check_note(&self, spoken: &str) -> Option<Check> {
        if !self.ai_wanted() || !self.ai_edits() {
            return None;
        }
        let cleaner = self.ai.as_ref().and_then(|source| source())?;
        let check = Check {
            token: Arc::default(),
            answer: Arc::default(),
        };
        let (token, answer) = (Arc::clone(&check.token), Arc::clone(&check.answer));
        let spoken = spoken.to_owned();
        let spawned = (self.spawn)(Box::new(move || {
            let ready = cleaner.prepare(&token, &Progress::default()).is_ok();
            let verdict = if ready && !token.is_cancelled() {
                let limit = Duration::from_millis(CHECK_MS);
                match cleaner.edit(QUESTION, &spoken, limit, &token) {
                    Attempt::Done(text) | Attempt::Remote { text, .. } => Verdict::parse(&text),
                    _ => None,
                }
            } else {
                None
            };
            let _ = answer.set(verdict);
        }));
        spawned.is_ok().then_some(check)
    }

    fn note_sensitivity(&self) -> Sensitivity {
        if !self.note_commands {
            return Sensitivity::Off;
        }
        let stored = self.storage.settings.get(DETECT_SETTING);
        stored
            .and_then(|value| value.as_str().map(Sensitivity::from_key))
            .unwrap_or_default()
    }

    /// Looks at the transcript before any cleanup. True when it becomes a note: the live draft
    /// is out of the field again and nothing is typed.
    pub(super) fn takes_note(&mut self, session: u64, raw: &str) -> bool {
        if self.gate == hushpen_core::onboarding::KeyGate::Practice || raw.trim().is_empty() {
            return false;
        }
        let run = self.run_of(session);
        let asked = run.note.asked;
        let language = lock(&run.found)
            .language
            .clone()
            .or_else(|| run.pending.language_requested.clone())
            .filter(|language| language != "auto");
        let known = language.is_none_or(|language| has_commands(&language));
        let decision = if known && (asked || self.note_target()) {
            classify(raw, self.note_sensitivity().into())
        } else {
            Decision::Dictation { unsure: None }
        };
        let capture = match decision {
            Decision::Capture(capture) => Some(capture),
            Decision::Dictation { unsure } if !asked => {
                self.run_of(session).note.unsure = unsure;
                None
            }
            Decision::Dictation { .. } => None,
        };
        let capture = capture.or_else(|| {
            asked.then(|| Capture {
                kind: Kind::Note,
                confidence: 1.0,
                body: raw.trim().to_owned(),
            })
        });
        let Some(mut capture) = capture else {
            return false;
        };
        capture.body = self.rule_cleanup(&capture.body);
        if capture.body.trim().is_empty() {
            return false;
        }
        let run = self.run_of(session);
        run.cancel_draft();
        if run.draft.as_ref().is_some_and(|draft| draft.left_words()) {
            // The field changed and keeps the words, so this stays a dictation.
            return false;
        }
        run.draft = None;
        run.note.capture = Some(capture);
        true
    }

    /// Whether the app in front may lose words to a note: a terminal and a code editor never do.
    fn note_target(&self) -> bool {
        match &self.insert {
            InsertSupport::Ready(inserter) => notes::may_take(&inserter.target().classes),
            _ => true,
        }
    }

    /// Saves the note of a session that has one. `spoken` is what would have been typed. False
    /// when there is none or it could not be saved: the words are then typed.
    pub(super) fn save_note(&mut self, session: u64, spoken: &str) -> bool {
        let part = &mut self.run_of(session).note;
        let asked = part.asked;
        let Some(capture) = part.capture.take() else {
            return false;
        };
        let source = if asked { "notes" } else { "dictation" };
        let Some(id) = self.write_note(&capture, spoken, source) else {
            return false;
        };
        self.last_text = Some(spoken.to_owned());
        self.run_of(session).note.saved = Some(id.clone());
        self.note_offer = Some(Offer {
            what: What::Saved {
                id,
                instead: (!asked).then(|| (spoken.to_owned(), None)),
            },
            since: (self.clock)(),
        });
        true
    }

    fn write_note(&mut self, capture: &Capture, spoken: &str, source: &str) -> Option<String> {
        let draft = structure(capture.kind, &capture.body);
        let mut made = note::Note::new(draft, spoken, source, history::now_ms());
        if made.kind == Kind::Reminder {
            made.remind_at = remind_at(spoken, made.created_at);
        }
        if let Err(error) = note::save(&self.storage.database, &made, &[]) {
            log::error!("{HISTORY_WRITE_FAILED} the note was not saved: {error}");
            hook::record_event("note", "write-failed");
            return None;
        }
        hook::record_event("note", &format!("saved {}", capture.kind.key()));
        self.notes_revision += 1;
        Some(made.id)
    }

    /// The history row of a session is saved. A note gets its recording and the time of each
    /// line; a typed text that may be a note starts its question.
    pub(super) fn note_row(&mut self, session: u64, row: &str, typed: Option<&str>) {
        let part = std::mem::take(&mut self.run_of(session).note);
        if let Some(id) = part.saved {
            self.attach_note(&id, row);
            if let Some(Offer {
                what: What::Saved { id: shown, instead },
                ..
            }) = &mut self.note_offer
                && *shown == id
                && let Some((_, known)) = instead
            {
                *known = Some(row.to_owned());
            }
        } else if let (Some(capture), Some(spoken)) = (part.unsure, typed) {
            hook::record_event("note", "unsure");
            self.note_offer = Some(Offer {
                what: What::Keep {
                    capture,
                    spoken: spoken.to_owned(),
                    row: row.to_owned(),
                    check: self.check_note(spoken),
                },
                since: (self.clock)(),
            });
        }
    }

    fn attach_note(&mut self, id: &str, row: &str) {
        match note::attach(&self.storage.database, id, row) {
            Ok(()) => self.notes_revision += 1,
            Err(error) => log::warn!("a note has no recording: {error}"),
        }
    }

    /// One tick: ends an offer that ran out or that a new dictation made stale.
    /// Shows the reminders whose time has come, also those of a time when Hushpen was closed,
    /// and looks again every few seconds for as long as the app runs. A clock, not one long
    /// timer: a computer that slept would wake with the timer still waiting.
    pub fn watch_reminders(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(due) =
                    this.update(cx, |me, cx| me.take_due_reminders(history::now_ms(), cx))
                else {
                    break;
                };
                for note in due {
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(error) =
                                hushpen_platform::notify::show("Reminder", &note.title)
                            {
                                log::warn!("the reminder could not be shown: {error}");
                            }
                        })
                        .detach();
                }
                cx.background_executor().timer(REMINDER_LOOK).await;
            }
        })
        .detach();
    }

    /// The due reminders, each marked as shown first, so one can never repeat every few
    /// seconds. One that cannot be marked (a read-only file, a data folder move) waits.
    pub(super) fn take_due_reminders(
        &mut self,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> Vec<note::Note> {
        let db = &self.storage.database;
        let mut due = note::due(db, now_ms).unwrap_or_else(|error| {
            log::warn!("reminders could not be read: {error}");
            Vec::new()
        });
        due.retain(|one| note::reminded(db, &one.id).is_ok());
        if !due.is_empty() {
            self.notes_changed(cx);
        }
        due
    }

    pub(super) fn watch_notes(&mut self, cx: &mut Context<Self>) {
        // "Undo paste" and "Add word?" come first, and the question waits for them.
        let waits = self.undo.is_some() || self.learning_asks();
        let now = (self.clock)();
        let dictating = self.dictating();
        let Some(offer) = &mut self.note_offer else {
            return;
        };
        if let What::Keep { check, .. } = &mut offer.what
            && let Some(running) = check
        {
            let answer = running.answer.get().copied();
            if answer == Some(Some(Verdict::Dictation)) {
                hook::record_event("note", "the model says text");
                self.note_offer = None;
                return;
            }
            if answer.is_some() || now.saturating_sub(offer.since) >= CHECK_MS {
                *check = None;
                offer.since = now;
                cx.notify();
            }
        }
        let hold = match offer.what {
            What::Keep { .. } => {
                if waits {
                    offer.since = now;
                }
                KEEP_MS
            }
            What::Saved { .. } => SAVED_MS,
        };
        if dictating || now.saturating_sub(offer.since) >= hold {
            self.note_offer = None;
            cx.notify();
        }
    }

    /// What the flow bar shows about a note.
    pub fn note_ask(&self) -> Option<Ask> {
        let offer = self.note_offer.as_ref().filter(|_| !self.dictating())?;
        Some(match &offer.what {
            What::Keep { check: Some(_), .. } => return None,
            What::Keep { .. } => Ask::KeepNote,
            What::Saved { instead: None, .. } => Ask::NoteKept,
            What::Saved { .. } => Ask::NoteSaved,
        })
    }

    /// The one button of [`Self::note_ask`].
    pub fn answer_note(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let offer = self
            .note_offer
            .take()
            .filter(|_| !self.dictating())
            .ok_or("That note can no longer be changed.")?;
        cx.notify();
        match offer.what {
            What::Keep {
                capture,
                spoken,
                row,
                ..
            } => {
                let id = self
                    .write_note(&capture, &spoken, "dictation")
                    .ok_or("The note could not be saved.")?;
                self.attach_note(&id, &row);
                self.note_offer = Some(Offer {
                    what: What::Saved { id, instead: None },
                    since: (self.clock)(),
                });
            }
            What::Saved { id, instead } => {
                note::delete(&self.storage.database, &id).map_err(|error| error.to_string())?;
                self.notes_revision += 1;
                let Some((spoken, row)) = instead else {
                    hook::record_event("note", "removed");
                    return Ok(());
                };
                hook::record_event("note", "inserted instead");
                if let Some(row) = row {
                    let db = &self.storage.database;
                    if let Err(error) = history::set_insert_outcome(db, &row, "pasted") {
                        log::warn!("the history row was not updated: {error}");
                    }
                    self.history_changed(cx);
                }
                self.paste_text(spoken, None, cx);
            }
        }
        Ok(())
    }

    /// Starts a recording that becomes a note, or ends the running one.
    pub fn record_note(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.machine.state() != State::Listening {
            self.note_next = true;
        }
        let result = self.dispatch(AppEvent::HomeToggle, cx);
        self.note_next = false;
        result
    }

    /// Whether the running session was started on the Notes page.
    pub fn recording_note(&self) -> bool {
        self.machine.state() == State::Listening
            && self
                .runs
                .get(&self.machine.session())
                .is_some_and(|run| run.note.asked)
    }

    /// Counts the changes to the notes, so the Notes page reads them again.
    pub fn notes_revision(&self) -> u64 {
        self.notes_revision
    }

    /// The Notes page or a meeting changed a note.
    pub fn notes_changed(&mut self, cx: &mut Context<Self>) {
        self.notes_revision += 1;
        cx.notify();
    }

    /// `hookctl state` `pipeline.note`. No words.
    pub(super) fn note_json(&self) -> Value {
        json!({ "ask": self.note_ask().map(Ask::key) })
    }
}
