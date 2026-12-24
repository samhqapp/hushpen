//! Learn corrected words. After a paste the field is read every two seconds on a worker
//! thread while it keeps the focus. When the watch ends (focus moved, the next dictation, two
//! minutes, the text went, or the field cannot be read) the last fix it saw becomes a
//! suggestion under the History row, and the flow bar asks to add it. Field text stays in
//! memory and is never logged or saved. Hushpen never changes the text in the other app.

use super::{Controller, InsertSupport};
use crate::hook;
use gpui_kit::Context;
use hushpen_core::dictionary::{self, Entry};
use hushpen_core::insert::Outcome;
use hushpen_core::learn::{self, Fix, READ_EVERY_MS, WATCH_MS};
use hushpen_platform::insert::FieldWatch;
use hushpen_store::suggestion::{self, Kind, State, Suggestion};
use hushpen_store::{dictionary as store, history};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// How long the flow bar asks to add a fixed word.
pub(super) const ASK_MS: u64 = 8_000;
/// How long "Added" with its Undo stays after an Add.
pub(super) const ADDED_MS: u64 = 5_000;

/// What the read jobs share with the main thread.
#[derive(Default)]
struct Reads {
    field: Option<Box<dyn FieldWatch>>,
    watch: Option<learn::Watch>,
    busy: bool,
    ended: bool,
}

/// The watch of the newest paste.
pub(super) struct Watching {
    row_id: String,
    raw: String,
    pasted: String,
    started: u64,
    next_read: u64,
    reads: Arc<Mutex<Reads>>,
}

/// The suggestion the flow bar shows, and when it was asked or added.
pub(super) struct Asking {
    suggestion: Suggestion,
    since: u64,
    added: bool,
}

fn lock(reads: &Mutex<Reads>) -> std::sync::MutexGuard<'_, Reads> {
    reads
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One read on a worker thread. The lock is not held during the AX call, so the main thread
/// never waits for a slow app. `open` gives the field on the first read.
fn read_once(reads: &Mutex<Reads>, open: Option<&dyn Fn() -> Option<Box<dyn FieldWatch>>>) {
    let (field, mut watch) = {
        let mut reads = lock(reads);
        (reads.field.take(), reads.watch.take())
    };
    let field = field.or_else(|| open.and_then(|open| open()));
    let value = field.as_ref().and_then(|field| field.read());
    let going = watch
        .as_mut()
        .is_some_and(|watch| watch.see(value.as_deref()));
    let mut reads = lock(reads);
    (reads.field, reads.watch) = (field, watch);
    reads.ended = !going;
    reads.busy = false;
}

impl Controller {
    /// Starts watching the field the paste of `session` went into.
    pub(super) fn watch_paste(&mut self, session: u64, row_id: String, pasted: &str) {
        self.watching = None;
        let pasted_ok = {
            let slot = self.last_insert.lock().unwrap_or_else(|p| p.into_inner());
            slot.as_ref().is_some_and(|(owner, _, report)| {
                *owner == session && report.outcome == Outcome::Pasted
            })
        };
        let (InsertSupport::Ready(inserter), Some(target)) = (&self.insert, &self.paste_target)
        else {
            return;
        };
        if !pasted_ok || target.own || pasted.trim().is_empty() {
            return;
        }
        let raw = self
            .runs
            .get(&session)
            .map(|run| run.pending.raw.clone())
            .unwrap_or_default();
        let reads = Arc::new(Mutex::new(Reads {
            busy: true,
            watch: Some(learn::Watch::new(pasted)),
            ..Reads::default()
        }));
        let (inserter, target, job_reads) =
            (Arc::clone(inserter), target.clone(), Arc::clone(&reads));
        let spawned = (self.spawn)(Box::new(move || {
            read_once(&job_reads, Some(&|| inserter.watch(&target)));
        }));
        if spawned.is_err() {
            return;
        }
        let now = (self.clock)();
        self.watching = Some(Watching {
            row_id,
            raw,
            pasted: pasted.to_owned(),
            started: now,
            next_read: now + READ_EVERY_MS,
            reads,
        });
    }

    /// One tick of the watch and the bar's question: reads the field again when it is time,
    /// and ends what is over.
    pub(super) fn watch_learn(&mut self, cx: &mut Context<Self>) {
        let now = (self.clock)();
        let dictating = self.dictating();
        if let Some(asking) = &self.asking {
            let hold = if asking.added { ADDED_MS } else { ASK_MS };
            if dictating || now.saturating_sub(asking.since) >= hold {
                self.asking = None;
                cx.notify();
            }
        }
        let Some(watching) = &mut self.watching else {
            return;
        };
        let (ended, busy) = {
            let reads = lock(&watching.reads);
            (reads.ended, reads.busy)
        };
        if busy {
            // A read is under way; what it sees still counts.
            return;
        }
        if ended || dictating || now.saturating_sub(watching.started) >= WATCH_MS {
            let watching = self.watching.take().expect("checked above");
            let fix = {
                let mut reads = lock(&watching.reads);
                reads.field = None;
                reads.watch.take().and_then(learn::Watch::fix)
            };
            hook::record_event(
                "learn",
                if fix.is_some() {
                    "watch fixed"
                } else {
                    "watch ended"
                },
            );
            if let Some(fix) = fix {
                self.offer_fix(&watching, fix, cx);
            }
            return;
        }
        if now < watching.next_read {
            return;
        }
        watching.next_read = now + READ_EVERY_MS;
        let job_reads = Arc::clone(&watching.reads);
        lock(&job_reads).busy = true;
        let spawned = (self.spawn)(Box::new(move || read_once(&job_reads, None)));
        if spawned.is_err() {
            let mut reads = lock(&watching.reads);
            (reads.busy, reads.ended) = (false, true);
        }
    }

    /// Whether a watch or the bar's question still needs the tick.
    pub(super) fn learning(&self) -> bool {
        self.watching.is_some() || self.asking.is_some()
    }

    /// Whether the bar asks about a word now.
    pub(super) fn learning_asks(&self) -> bool {
        self.asking.is_some()
    }

    fn offer_fix(&mut self, watching: &Watching, fix: Fix, cx: &mut Context<Self>) {
        let heard = learn::heard_in_raw(&watching.raw, &watching.pasted, &fix.heard);
        if dictionary::validate(&fix.write, Some(&heard), &self.dictionary(), None).is_err() {
            hook::record_event("learn", "skipped known");
            return;
        }
        let kind = if learn::needs_context(&heard, hushpen_platform::spell::known) {
            Kind::Real
        } else {
            Kind::Word
        };
        match suggestion::add(
            &self.storage.database,
            &watching.row_id,
            &heard,
            &fix.write,
            kind,
        ) {
            Ok(Some(suggestion)) => {
                hook::record_event("learn", "offered");
                self.asking = Some(Asking {
                    suggestion,
                    since: (self.clock)(),
                    added: false,
                });
                self.history_changed(cx);
            }
            Ok(None) => hook::record_event("learn", "skipped never"),
            Err(error) => log::warn!("a learned word was not saved: {error}"),
        }
    }

    /// With AI cleanup off, a real-word entry changes nothing by itself: the row shows
    /// "cloud → Claude?" for each one its text has.
    pub(super) fn hint_real_words(&mut self, row_id: &str, text: &str) {
        if self.ai_wanted() {
            return;
        }
        for entry in self.dictionary().iter().filter(|entry| entry.needs_context) {
            let Some(heard) = entry.heard_as.as_deref() else {
                continue;
            };
            if dictionary::contains_phrase(text, heard)
                && let Err(error) = suggestion::add(
                    &self.storage.database,
                    row_id,
                    heard,
                    &entry.phrase,
                    Kind::Hint,
                )
            {
                log::warn!("a hint was not saved: {error}");
            }
        }
    }

    /// The word the flow bar asks about, and whether it was just added.
    pub fn learn_offer(&self) -> Option<(String, bool)> {
        let asking = self.asking.as_ref()?;
        (!self.dictating()).then(|| (asking.suggestion.write.clone(), asking.added))
    }

    /// The flow bar's Add.
    pub fn add_offered(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let id = self
            .asking
            .as_ref()
            .filter(|asking| !asking.added)
            .map(|asking| asking.suggestion.id)
            .ok_or("There is no word to add.")?;
        self.add_suggestion(id, cx)?;
        if let Some(asking) = &mut self.asking {
            asking.added = true;
            asking.since = (self.clock)();
        }
        cx.notify();
        Ok(())
    }

    /// The flow bar's Undo after an Add: the entry goes and the suggestion is open again.
    pub fn undo_added(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let asking = self
            .asking
            .take()
            .filter(|asking| asking.added)
            .ok_or("There is nothing to undo.")?;
        let db = &self.storage.database;
        let entry = suggestion::get(db, asking.suggestion.id)
            .map_err(|error| error.to_string())?
            .and_then(|suggestion| suggestion.entry_id);
        if let Some(entry) = entry {
            store::delete(db, entry).map_err(|error| error.to_string())?;
        }
        suggestion::set_state(db, asking.suggestion.id, State::Open, None)
            .map_err(|error| error.to_string())?;
        hook::record_event("learn", "undone");
        self.dictionary_revision += 1;
        self.history_changed(cx);
        Ok(())
    }

    /// Add on a suggestion: a fixed word becomes a Dictionary entry; a hint fixes the text of
    /// its row only.
    pub fn add_suggestion(&mut self, id: i64, cx: &mut Context<Self>) -> Result<(), String> {
        let storage = std::rc::Rc::clone(&self.storage);
        let db = &storage.database;
        let found = suggestion::get(db, id)
            .map_err(|error| error.to_string())?
            .ok_or("That suggestion is gone.")?;
        let entry_id = match found.kind {
            Kind::Word | Kind::Real => {
                let entry = store::add_learned(
                    db,
                    &found.write,
                    Some(&found.heard),
                    found.kind == Kind::Real,
                )
                .map_err(|error| error.to_string())?;
                self.dictionary_revision += 1;
                Some(entry.id)
            }
            Kind::Hint => {
                let row = history::get(db, &found.transcript_id)
                    .map_err(|error| error.to_string())?
                    .ok_or("That transcript is no longer in the history.")?;
                let rule = Entry {
                    id: 0,
                    phrase: found.write.clone(),
                    heard_as: Some(found.heard.clone()),
                    needs_context: false,
                };
                let text =
                    dictionary::apply(row.final_text.as_deref().unwrap_or_default(), &[rule]);
                history::set_final_text(db, &row.id, &text).map_err(|error| error.to_string())?;
                self.cleanup_undone(&row.id, text, cx);
                None
            }
        };
        suggestion::set_state(db, id, State::Added, entry_id).map_err(|error| error.to_string())?;
        hook::record_event("learn", "added");
        self.history_changed(cx);
        Ok(())
    }

    /// ✕ hides a suggestion until the row is reprocessed; Never turns the pair down for good.
    pub fn dismiss_suggestion(
        &mut self,
        id: i64,
        never: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let state = if never { State::Never } else { State::Hidden };
        suggestion::set_state(&self.storage.database, id, state, None)
            .map_err(|error| error.to_string())?;
        if self
            .asking
            .as_ref()
            .is_some_and(|asking| asking.suggestion.id == id)
        {
            self.asking = None;
        }
        hook::record_event("learn", if never { "never" } else { "hidden" });
        self.history_changed(cx);
        Ok(())
    }

    /// Counts the changes to the Dictionary made here, so its page reads the list again.
    pub fn dictionary_revision(&self) -> u64 {
        self.dictionary_revision
    }

    /// `hookctl state` `pipeline.learn`. No field text.
    pub(super) fn learn_json(&self) -> Value {
        json!({
            "watching": self.watching.as_ref().map(|watching| watching.row_id.as_str()),
            "offer": self.asking.as_ref().map(|asking| json!({
                "id": asking.suggestion.id,
                "added": asking.added,
            })),
        })
    }
}
