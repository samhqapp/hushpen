//! The Dictionary view: words for the whisper prompt, and "heard as" to "write as"
//! replacements for the cleaned text, and the word packs that add ready lists of them.
//!
//! The entries live in the history database; which packs are on lives in the settings. The dictation controller reads them from there at
//! the start of each dictation, so every change here applies to the next one.

pub mod packs;
pub mod panel;

use crate::hook;
use crate::storage::Storage;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, FocusHandle, Window};
use hushpen_core::dictionary::Entry;
use hushpen_store::dictionary as store;
use serde_json::{Value, json};
use std::rc::Rc;

pub struct Dictionary {
    storage: Rc<Storage>,
    entries: Vec<Entry>,
    /// "Write as": the word or phrase.
    phrase: Entity<InputState>,
    /// "Heard as": optional spoken text that this phrase replaces.
    heard: Entity<InputState>,
    /// The entry the form is changing, or `None` while it adds a new one.
    editing: Option<i64>,
    message: Option<String>,
    /// The last dictation, open on the page to fix a word in it, and its text before that.
    correction: Option<(Entity<InputState>, String)>,
    pub(crate) submit_focus: FocusHandle,
    pub(crate) cancel_focus: FocusHandle,
    learn_focus: FocusHandle,
    /// Edit Last Dictation, and the button of its field.
    correct_focus: [FocusHandle; 2],
    /// Edit and Delete of each row.
    pub(crate) row_focus: Vec<[FocusHandle; 2]>,
    /// The switch and Preview of each pack.
    pub(crate) pack_focus: Vec<[FocusHandle; 2]>,
    /// The pack whose words the preview sheet shows, by its place in [`packs::all`].
    preview: Option<usize>,
    pub(crate) sheet_trap: FocusHandle,
    pub(crate) sheet_done: FocusHandle,
}

/// The entries a dictation uses: the user's own, then the words of the packs that are on. A
/// database that cannot be read counts as an empty one: a dictation must not fail because of it.
pub fn dictation_entries(storage: &Storage) -> Vec<Entry> {
    let mut entries = store::list(&storage.database).unwrap_or_else(|error| {
        log::warn!("the dictionary could not be read: {error}");
        Vec::new()
    });
    entries.extend(packs::entries_on(storage));
    entries
}

/// Reads the list again when the controller added or took back a learned word.
pub fn follow_learned(
    dictionary: &Entity<Dictionary>,
    controller: &Entity<crate::controller::Controller>,
    cx: &mut App,
) {
    let dictionary = dictionary.downgrade();
    let mut seen = controller.read(cx).dictionary_revision();
    cx.observe(controller, move |controller, cx| {
        let now = controller.read(cx).dictionary_revision();
        if now != seen {
            seen = now;
            let _ = dictionary.update(cx, |dictionary, cx| dictionary.reload(cx));
        }
    })
    .detach();
}

impl Dictionary {
    pub fn new(storage: Rc<Storage>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let phrase =
            cx.new(|cx| InputState::new(window, cx).placeholder("Word or phrase to write"));
        let heard = cx.new(|cx| InputState::new(window, cx).placeholder("Heard as (optional)"));
        for input in [&phrase, &heard] {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    // A refusal shows in the message row.
                    let _ = this.submit(window, cx);
                }
            })
            .detach();
        }
        let mut dictionary = Self {
            storage,
            entries: Vec::new(),
            phrase,
            heard,
            editing: None,
            message: None,
            correction: None,
            submit_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            learn_focus: cx.focus_handle().tab_stop(true),
            correct_focus: [
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
            ],
            row_focus: Vec::new(),
            pack_focus: packs::all()
                .iter()
                .map(|_| {
                    [
                        cx.focus_handle().tab_stop(true),
                        cx.focus_handle().tab_stop(true),
                    ]
                })
                .collect(),
            preview: None,
            sheet_trap: cx.focus_handle(),
            sheet_done: cx.focus_handle().tab_stop(true),
        };
        dictionary.reload(cx);
        dictionary
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn editing(&self) -> Option<i64> {
        self.editing
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn phrase_input(&self) -> &Entity<InputState> {
        &self.phrase
    }

    pub fn heard_input(&self) -> &Entity<InputState> {
        &self.heard
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        match store::list(&self.storage.database) {
            Ok(entries) => self.entries = entries,
            Err(error) => self.message = Some(error.to_string()),
        }
        while self.row_focus.len() < self.entries.len() {
            self.row_focus.push([
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
            ]);
        }
        self.row_focus.truncate(self.entries.len());
        if self
            .editing
            .is_some_and(|id| !self.entries.iter().any(|entry| entry.id == id))
        {
            self.editing = None;
        }
        cx.notify();
    }

    fn settle(
        &mut self,
        result: Result<(), store::DictionaryError>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match result {
            Ok(()) => {
                self.message = None;
                self.reload(cx);
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.message = Some(message.clone());
                hook::record_event("dictionary", "refused");
                cx.notify();
                Err(message)
            }
        }
    }

    /// Saves a new entry. A blank `heard_as` makes a word for the prompt only.
    pub fn add(
        &mut self,
        phrase: &str,
        heard_as: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = store::add(&self.storage.database, phrase, Some(heard_as)).map(|_| ());
        let saved = self.settle(result, cx);
        if saved.is_ok() {
            hook::record_event("dictionary", "added");
        }
        saved
    }

    pub fn update(
        &mut self,
        id: i64,
        phrase: &str,
        heard_as: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = store::update(&self.storage.database, id, phrase, Some(heard_as)).map(|_| ());
        let saved = self.settle(result, cx);
        if saved.is_ok() {
            hook::record_event("dictionary", "edited");
        }
        saved
    }

    pub fn remove(&mut self, id: i64, cx: &mut Context<Self>) -> Result<(), String> {
        let result = store::delete(&self.storage.database, id);
        let removed = self.settle(result, cx);
        if removed.is_ok() {
            hook::record_event("dictionary", "deleted");
        }
        removed
    }

    /// What the Add or Save button does: saves the form and, when it worked, empties it.
    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let phrase = self.phrase.read(cx).value().to_string();
        let heard = self.heard.read(cx).value().to_string();
        match self.editing {
            Some(id) => self.update(id, &phrase, &heard, cx)?,
            None => self.add(&phrase, &heard, cx)?,
        }
        self.editing = None;
        self.fill("", "", window, cx);
        self.phrase.update(cx, |input, cx| input.focus(window, cx));
        Ok(())
    }

    /// What an Edit button does: puts the entry into the form.
    pub fn start_edit(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(entry) = self.entries.iter().find(|entry| entry.id == id).cloned() else {
            return Err("that entry is not in the dictionary".into());
        };
        self.editing = Some(id);
        self.message = None;
        self.fill(
            &entry.phrase,
            entry.heard_as.as_deref().unwrap_or(""),
            window,
            cx,
        );
        self.phrase.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
        Ok(())
    }

    fn last_dictation(&self) -> Result<String, &'static str> {
        hushpen_store::history::latest_dictation_text(&self.storage.database)
            .map_err(|_| "Could not read History.")?
            .ok_or("Dictate something first and keep it in History.")
    }

    /// Opens the last dictation on the page to fix a word in it, or closes it.
    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.message = None;
        if self.correction.take().is_none() {
            match self.last_dictation() {
                Ok(text) => {
                    // The field has one line and drops a line break without a space.
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let input = cx.new(|cx| InputState::new(window, cx));
                    input.update(cx, |input, cx| {
                        input.set_value(text.clone(), window, cx);
                        input.focus(window, cx);
                    });
                    cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            this.learn_from_edit(window, cx);
                        }
                    })
                    .detach();
                    self.correction = Some((input, text));
                }
                Err(message) => self.message = Some(message.to_owned()),
            }
        }
        cx.notify();
    }

    fn learn_from_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((input, original)) = self.correction.clone() else {
            return;
        };
        let edited = input.read(cx).value().to_string();
        self.learn(Some(original), Some(edited), window, cx);
        if self.message.is_none() {
            self.correction = None;
        }
    }

    fn learn_from_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        self.learn(None, copied, window, cx);
    }

    /// Fills the form with the word that `edited` changes in `original`, or in the last
    /// dictation without one.
    fn learn(
        &mut self,
        original: Option<String>,
        edited: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| {
            if self.editing.is_some()
                || !self.phrase.read(cx).value().is_empty()
                || !self.heard.read(cx).value().is_empty()
            {
                return Err("Finish or clear the current entry first.");
            }
            let original = original.map_or_else(|| self.last_dictation(), Ok)?;
            let edited = edited.ok_or("Copy the corrected dictation first.")?;
            let (phrase, heard) = hushpen_core::dictionary::correction(&original, &edited).ok_or(
                "Fix one word or phrase in your whole last dictation. Keep at least two other words.",
            )?;
            self.fill(&phrase, &heard, window, cx);
            self.phrase.update(cx, |input, cx| input.focus(window, cx));
            Ok(())
        })();
        self.message = result.err().map(str::to_owned);
        cx.notify();
    }

    pub fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            self.message = None;
            self.fill("", "", window, cx);
            cx.notify();
        }
    }

    fn fill(&self, phrase: &str, heard: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.phrase.update(cx, |input, cx| {
            input.set_value(phrase.to_owned(), window, cx)
        });
        self.heard.update(cx, |input, cx| {
            input.set_value(heard.to_owned(), window, cx)
        });
    }

    pub fn pack_on(&self, id: &str) -> bool {
        packs::is_on(&self.storage, id)
    }

    /// Turns the pack `id` on or off. The next dictation uses its words.
    pub fn toggle_pack(&mut self, id: &str, cx: &mut Context<Self>) {
        let on = !self.pack_on(id);
        match self
            .storage
            .settings
            .set(packs::SETTING, packs::turned(&self.storage, id, on))
        {
            Ok(()) => {
                self.message = None;
                hook::record_event(
                    "dictionary",
                    &format!("pack {id} {}", if on { "on" } else { "off" }),
                );
            }
            Err(error) => {
                self.message = Some(format!("The word list could not be saved: {error}"));
            }
        }
        cx.notify();
    }

    /// The pack the preview sheet shows.
    pub fn preview(&self) -> Option<&'static packs::Pack> {
        self.preview.and_then(|index| packs::all().get(index))
    }

    /// Opens the preview sheet of the pack at `index` with the focus on Done.
    pub fn open_preview(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= packs::all().len() {
            return;
        }
        self.preview = Some(index);
        window.focus(&self.sheet_done, cx);
        hook::record_event("dictionary", "pack preview");
        cx.notify();
    }

    /// Closes the preview and gives the focus back to its Preview button.
    pub fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.preview else {
            return;
        };
        self.dismiss_preview(cx);
        if let Some([_, preview]) = self.pack_focus.get(index) {
            window.focus(preview, cx);
        }
    }

    /// Closes the preview without moving the focus, for a view change that hides it.
    pub fn dismiss_preview(&mut self, cx: &mut Context<Self>) {
        if self.preview.take().is_some() {
            cx.notify();
        }
    }

    pub fn state_json(&self, cx: &App) -> Value {
        json!({
            "count": self.entries.len(),
            "entries": self.entries.iter().map(|entry| json!({
                "id": entry.id,
                "phrase": entry.phrase,
                "heard_as": entry.heard_as,
            })).collect::<Vec<_>>(),
            "editing": self.editing,
            "message": self.message,
            "form": {
                "phrase": self.phrase.read(cx).value().to_string(),
                "heard_as": self.heard.read(cx).value().to_string(),
            },
            "read_only": self.storage.database.read_only(),
            "packs": packs::all().iter().map(|pack| json!({
                "id": pack.id,
                "on": self.pack_on(pack.id),
                "words": pack.words().len(),
            })).collect::<Vec<_>>(),
            "preview": self.preview().map(|pack| pack.id),
        })
    }
}

#[cfg(test)]
mod tests;
