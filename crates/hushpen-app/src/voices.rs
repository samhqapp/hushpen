//! The voices the user makes from a recording, for NeuTTS. The sheet lists them with a sample,
//! rename, delete and Use, and its second page makes one: record or choose a file, check the
//! words in it, name it. The recording, the words and the voice stay in `voices/<id>/` on this
//! computer (see `hushpen_store::voices`).
//!
//! The words are written down by the speech model of this computer when there is one, and the user
//! can correct them. The voice itself is made by the voice worker (`tts_host::make_voice`).

pub mod sheet;
#[cfg(test)]
mod tests;

use crate::controller::CancelToken;
use crate::hook;
use crate::import::ImportRunner;
use crate::mic::{CaptureUse, Mic};
use crate::models::{ModelState, Models, Row, Spawner};
use crate::read_aloud::ReadAloud;
use crate::storage::Storage;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Window};
use hushpen_audio::Player;
use hushpen_audio::voice_clip::Clip;
use hushpen_core::catalog::ModelKind;
use hushpen_core::neutts::{self, CLIP_FILE, LANGUAGES, Reference};
use hushpen_core::transcript::strip_blank_markers;
use hushpen_engine::{ImportSpec, JobOutcome};
use hushpen_store::voices::{Library, VoiceEntry};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// The longest take. The clip keeps at most its first 8 seconds of speech.
pub const TAKE_SECONDS: u32 = 10;
/// How often the playback of the recording looks whether it has finished.
const PLAY_POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    List,
    Add,
}

impl Page {
    fn key(self) -> &'static str {
        match self {
            Page::List => "list",
            Page::Add => "add",
        }
    }
}

/// What the sheet is busy with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Idle,
    Recording {
        seconds: u32,
    },
    /// The take or the file is being made into a clip.
    Preparing,
    /// The voice is being made. It goes on when the sheet closes.
    Making,
}

enum Message {
    Prepared {
        job: u64,
        result: Result<Clip, String>,
    },
    /// The words the speech model heard, and their language; `None` when it heard none.
    Heard {
        job: u64,
        words: Option<(String, String)>,
    },
    Made(Result<(VoiceEntry, u32), String>),
}

/// The focus handles of one row of the list.
pub(crate) struct RowFocus {
    pub play: FocusHandle,
    pub rename: FocusHandle,
    pub delete: FocusHandle,
    pub choose: FocusHandle,
}

/// The focus handles of the sheet. `trap` is the sheet itself, which keeps Tab inside it.
pub(crate) struct SheetFocus {
    pub trap: FocusHandle,
    pub add: FocusHandle,
    pub done: FocusHandle,
    pub back: FocusHandle,
    pub save: FocusHandle,
    pub record: FocusHandle,
    pub play: FocusHandle,
    pub import: FocusHandle,
    pub language: FocusHandle,
    pub confirm: FocusHandle,
    pub cancel: FocusHandle,
    /// The download button of each missing model.
    pub missing: [FocusHandle; 3],
    /// The rows of the language menu.
    pub languages: Vec<FocusHandle>,
    pub rows: Vec<RowFocus>,
}

/// Makes the voice of the recording in a folder: the library's warnings, or why there is none.
pub type Maker = Arc<dyn Fn(&Path) -> Result<u32, String> + Send + Sync>;

pub struct Parts {
    pub storage: Rc<Storage>,
    /// `None` where no microphone can record, as in the pixel tests.
    pub mic: Option<Entity<Mic>>,
    pub models: Entity<Models>,
    pub read: Entity<ReadAloud>,
    /// The speech model of this computer, which writes the words down.
    pub hear: ImportRunner,
    pub make: Maker,
    pub spawn: Spawner,
    /// Plays into no device, for tests.
    pub silent: bool,
}

pub struct VoiceLibrary {
    library: Library,
    mic: Option<Entity<Mic>>,
    pub(crate) models: Entity<Models>,
    pub(crate) read: Entity<ReadAloud>,
    hear: ImportRunner,
    make: Maker,
    spawn: Spawner,
    silent: bool,
    window: AnyWindowHandle,
    messages: UnboundedSender<Message>,
    page: Option<Page>,
    work: Work,
    /// Counts the takes and the files, so a late answer about an old one is dropped.
    jobs: u64,
    /// The recording of the voice being made.
    clip: Option<Arc<Clip>>,
    /// Stops the speech model that writes the words down.
    hearing: Option<Arc<CancelToken>>,
    /// The words the speech model wrote, which a new recording may replace. Words the user typed
    /// stay.
    heard: String,
    language: String,
    language_open: bool,
    pub(crate) words: Entity<TextareaState>,
    pub(crate) name: Entity<InputState>,
    pub(crate) rename: Entity<InputState>,
    /// The voice whose name is being changed.
    renaming: Option<String>,
    /// The voice whose row asks to confirm the delete.
    deleting: Option<String>,
    /// Plays the recording.
    player: Option<Player>,
    /// Counts the playbacks, so the watch of an old one stops.
    plays: u64,
    notice: Option<String>,
    /// Where focus goes when the sheet closes.
    return_focus: Option<FocusHandle>,
    pub(crate) focus: SheetFocus,
}

impl VoiceLibrary {
    pub fn new(parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (messages, queue) = unbounded();
        cx.spawn(async move |this, cx| {
            let mut queue = queue;
            while let Some(message) = queue.next().await {
                if this.update(cx, |me, cx| me.handle(message, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        if let Some(mic) = &parts.mic {
            cx.observe(mic, |me, mic, cx| {
                if let Work::Recording { .. } = me.work
                    && mic.read(cx).session_use() != Some(CaptureUse::Voice)
                {
                    // The microphone failed or went away under the take.
                    me.work = Work::Idle;
                    me.notice = Some("The microphone stopped. Record again.".into());
                }
                if me.page.is_some() {
                    cx.notify();
                }
            })
            .detach();
        }
        // The rows show downloads and the voice that plays.
        cx.observe(&parts.models, |me, _, cx| me.repaint(cx))
            .detach();
        cx.observe(&parts.read, |me, _, cx| me.repaint(cx)).detach();
        let words = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("Type the words you say in the recording")
        });
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let rename = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        cx.subscribe_in(&name, window, |me, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && me.can_save(cx) {
                // A refusal shows in the notice row.
                let _ = me.save(cx);
            }
        })
        .detach();
        cx.subscribe_in(&rename, window, |me, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                // A refusal shows in the notice row.
                let _ = me.save_rename(Some(window), cx);
            }
        })
        .detach();
        let stop = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
        let focus = SheetFocus {
            trap: cx.focus_handle(),
            add: stop(cx),
            done: stop(cx),
            back: stop(cx),
            save: stop(cx),
            record: stop(cx),
            play: stop(cx),
            import: stop(cx),
            language: stop(cx),
            confirm: stop(cx),
            cancel: stop(cx),
            missing: [stop(cx), stop(cx), stop(cx)],
            languages: LANGUAGES.iter().map(|_| stop(cx)).collect(),
            rows: Vec::new(),
        };
        let mut me = Self {
            library: Library::new(parts.storage.data.voices_dir()),
            mic: parts.mic,
            models: parts.models,
            read: parts.read,
            hear: parts.hear,
            make: parts.make,
            spawn: parts.spawn,
            silent: parts.silent,
            window: window.window_handle(),
            messages,
            page: None,
            work: Work::Idle,
            jobs: 0,
            clip: None,
            hearing: None,
            heard: String::new(),
            language: LANGUAGES[0].to_owned(),
            language_open: false,
            words,
            name,
            rename,
            renaming: None,
            deleting: None,
            player: None,
            plays: 0,
            notice: None,
            return_focus: None,
            focus,
        };
        me.add_row_focus(cx);
        me
    }

    fn repaint(&self, cx: &mut Context<Self>) {
        if self.page.is_some() {
            cx.notify();
        }
    }

    pub fn page(&self) -> Option<Page> {
        self.page
    }

    pub fn work(&self) -> Work {
        self.work
    }

    /// A recording or a voice is being written, so the data folder must stay where it is.
    pub fn busy(&self) -> bool {
        self.work != Work::Idle || self.hearing()
    }

    pub fn clip(&self) -> Option<&Clip> {
        self.clip.as_deref()
    }

    /// The speech model is writing the words down.
    pub fn hearing(&self) -> bool {
        self.hearing.is_some()
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn language_open(&self) -> bool {
        self.language_open
    }

    pub fn playing_clip(&self) -> bool {
        self.player.is_some()
    }

    /// What went wrong last here, or with the sample of a voice.
    pub fn notice<'a>(&'a self, cx: &'a App) -> Option<&'a str> {
        self.notice.as_deref().or_else(|| {
            let read = self.read.read(cx);
            read.error().filter(|_| self.page == Some(Page::List))
        })
    }

    pub fn renaming(&self) -> Option<&str> {
        self.renaming.as_deref()
    }

    pub fn deleting(&self) -> Option<&str> {
        self.deleting.as_deref()
    }

    pub fn can_record(&self) -> bool {
        self.mic.is_some()
    }

    /// The microphone level while a take records.
    pub fn meter(&self, cx: &App) -> Vec<f32> {
        let mic = self.mic.as_ref();
        mic.map(|mic| mic.read(cx).meter()).unwrap_or_default()
    }

    /// The models a new voice in the chosen language needs that are not ready yet.
    pub fn missing<'a>(&self, cx: &'a App) -> Vec<&'a Row> {
        let japanese = (self.language == "ja").then_some(neutts::JAPANESE_ID);
        let models = self.models.read(cx);
        [neutts::MODEL_ID, neutts::ENCODER_ID]
            .into_iter()
            .chain(japanese)
            .filter_map(|id| models.row(id))
            .filter(|row| row.state != ModelState::Ready)
            .collect()
    }

    /// A speech model is on this computer, so the words fill in after a recording.
    pub fn writes_words(&self, cx: &App) -> bool {
        let rows = self.models.read(cx).all_rows();
        rows.iter()
            .any(|row| row.entry.kind == ModelKind::Speech && row.state == ModelState::Ready)
    }

    /// The models are there and nothing runs. Create says when the recording, the words or the name
    /// is missing.
    pub fn can_save(&self, cx: &App) -> bool {
        self.work == Work::Idle && self.missing(cx).is_empty()
    }

    fn add_row_focus(&mut self, cx: &mut Context<Self>) {
        while self.focus.rows.len() < self.read.read(cx).own_voices().len() {
            let stop = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
            let row = RowFocus {
                play: stop(cx),
                rename: stop(cx),
                delete: stop(cx),
                choose: stop(cx),
            };
            self.focus.rows.push(row);
        }
    }

    /// Reads the list again from disk and gives it to Read aloud.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let voices = self.library.list();
        self.read
            .update(cx, |read, cx| read.set_own_voices(voices, cx));
        self.add_row_focus(cx);
        cx.notify();
    }

    /// Opens the sheet on the voices, or on a new one while there is none, and puts focus in it.
    /// `back` gets the focus when it closes.
    pub fn open(&mut self, back: Option<FocusHandle>, cx: &mut Context<Self>) {
        self.return_focus = back;
        let none = self.read.read(cx).own_voices().is_empty();
        self.turn_to(if none { Page::Add } else { Page::List }, cx);
    }

    /// Shows `page` with focus on its first control.
    pub fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        self.show(page, cx);
        let focus = match page {
            Page::List => self.focus.add.clone(),
            Page::Add if self.can_record() => self.focus.record.clone(),
            Page::Add => self.focus.import.clone(),
        };
        self.in_window(cx, move |window, cx| window.focus(&focus, cx));
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == Page::Add && self.page != Some(Page::Add) && self.work != Work::Making {
            self.clip = None;
            self.heard.clear();
            self.set_words(String::new(), cx);
            self.set_name(self.free_name(), cx);
        }
        if page == Page::List {
            self.drop_work(cx);
        }
        self.page = Some(page);
        self.renaming = None;
        self.deleting = None;
        self.language_open = false;
        self.notice = None;
        self.stop_clip(cx);
        hook::record_event("voices", &format!("sheet {}", page.key()));
        cx.notify();
    }

    fn free_name(&self) -> String {
        (1..)
            .map(|n| match n {
                1 => "My voice".to_owned(),
                n => format!("My voice {n}"),
            })
            .find(|name| self.library.check_name(name, None).is_ok())
            .unwrap_or_default()
    }

    /// Closes the sheet and gives focus back to the control that opened it.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(cx);
        if let Some(focus) = self.return_focus.take() {
            window.focus(&focus, cx);
        }
    }

    /// Closes the sheet without moving focus, for a view change that hides it. A take is
    /// dropped and the sound stops.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.page.take().is_none() {
            return;
        }
        self.drop_work(cx);
        self.stop_clip(cx);
        self.stop_sample(cx);
        self.renaming = None;
        self.deleting = None;
        self.language_open = false;
        hook::record_event("voices", "sheet closed");
        cx.notify();
    }

    fn stop_sample(&mut self, cx: &mut Context<Self>) {
        if self.read.read(cx).previewed_voice().is_some() {
            self.read.update(cx, |read, cx| read.stop(cx));
        }
    }

    /// Reads with voice `id` from now on.
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let chosen = self.read.update(cx, |read, cx| read.use_own(id, cx));
        if let Err(why) = chosen {
            return self.refuse(why, cx);
        }
        self.notice = None;
        hook::record_event("voices", &format!("chosen {id}"));
        cx.notify();
        Ok(())
    }

    /// The play button of voice `id`: reads a sample with it, or stops the one that plays.
    pub fn toggle_sample(&mut self, id: &str, cx: &mut Context<Self>) {
        self.notice = None;
        // A refusal shows in the notice row, through `ReadAloud::error`.
        let _ = self.read.update(cx, |read, cx| read.preview_own(id, cx));
        cx.notify();
    }

    /// Shows the name field in the row of voice `id`.
    pub fn start_rename(&mut self, id: &str, cx: &mut Context<Self>) {
        let own = self.read.read(cx).own_voices();
        let Some(voice) = own.iter().find(|voice| voice.id == id) else {
            return;
        };
        let (name, field) = (voice.name.clone(), self.rename.clone());
        self.deleting = None;
        self.renaming = Some(id.to_owned());
        self.notice = None;
        self.in_window(cx, move |window, cx| {
            field.update(cx, |field, cx| {
                field.set_value(name, window, cx);
                field.focus(window, cx);
            });
        });
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.renaming = None;
        self.notice = None;
        cx.notify();
    }

    /// Keeps the name typed in the row that is being renamed. Focus goes back to its rename
    /// button when there is a window.
    pub fn save_rename(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(id) = self.renaming.clone() else {
            return Err("No voice is being renamed.".into());
        };
        let name = self.rename.read(cx).value().to_string();
        if let Err(problem) = self.library.check_name(&name, Some(&id)) {
            return self.refuse(problem.text().into(), cx);
        }
        if let Err(error) = self.library.rename(&id, &name) {
            log::warn!("VOICE_RENAME_FAILED {error}");
            return self.refuse("The new name could not be saved.".into(), cx);
        }
        self.cancel_rename(cx);
        hook::record_event("voices", &format!("renamed {id}"));
        self.changed(cx);
        let own = self.read.read(cx).own_voices();
        if let Some(window) = window
            && let Some(index) = own.iter().position(|voice| voice.id == id)
        {
            window.focus(&self.focus.rows[index].rename, cx);
        }
        Ok(())
    }

    /// Asks in the row of voice `id` whether to delete it.
    pub fn ask_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        self.renaming = None;
        self.deleting = Some(id.to_owned());
        cx.notify();
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.deleting = None;
        cx.notify();
    }

    /// Deletes voice `id` with its recording. Read aloud goes back to the default voice when it
    /// read with it.
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.read.read(cx).previewed_voice() == Some(id) {
            self.stop_sample(cx);
        }
        if let Err(error) = self.library.delete(id) {
            log::warn!("VOICE_DELETE_FAILED {error}");
            return self.refuse("The voice could not be deleted.".into(), cx);
        }
        self.deleting = None;
        self.notice = None;
        hook::record_event("voices", &format!("deleted {id}"));
        self.changed(cx);
        Ok(())
    }

    /// The record button: starts a take, or stops the one that runs.
    pub fn toggle_take(&mut self, cx: &mut Context<Self>) {
        match self.work {
            Work::Recording { .. } => self.stop_take(cx),
            Work::Idle => self.start_take(cx),
            Work::Preparing | Work::Making => {}
        }
    }

    /// Records the microphone as it is, for at most [`TAKE_SECONDS`].
    /// shortcut: a take is 16 kHz like every recording of the app, so the sounds above 8 kHz are
    /// missing from the voice; record at the rate of the microphone if voices sound dull.
    fn start_take(&mut self, cx: &mut Context<Self>) {
        let Some(mic) = self.mic.clone() else {
            return;
        };
        self.stop_clip(cx);
        if let Err(error) = mic.update(cx, |mic, cx| mic.start(CaptureUse::Voice, cx)) {
            self.notice = Some(match error.code {
                hushpen_core::error::MIC_BUSY => {
                    "The microphone is in use. Try again when it is free.".into()
                }
                _ => mic.read(cx).notice().map_or_else(
                    || "The microphone could not start.".into(),
                    |notice| notice.message.clone(),
                ),
            });
            cx.notify();
            return;
        }
        self.stop_hearing();
        self.notice = None;
        self.work = Work::Recording { seconds: 0 };
        self.jobs += 1;
        let job = self.jobs;
        hook::record_event("voices", "take start");
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                match this.update(cx, |me, cx| me.tick(job, cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// One second of take `job` has passed. Returns whether it still runs.
    fn tick(&mut self, job: u64, cx: &mut Context<Self>) -> bool {
        let Work::Recording { seconds } = self.work else {
            return false;
        };
        if job != self.jobs {
            return false;
        }
        let seconds = seconds + 1;
        self.work = Work::Recording { seconds };
        if seconds >= TAKE_SECONDS {
            self.stop_take(cx);
            return false;
        }
        cx.notify();
        true
    }

    /// Ends the take and makes it into the recording of the new voice.
    fn stop_take(&mut self, cx: &mut Context<Self>) {
        let (Work::Recording { .. }, Some(mic)) = (self.work, self.mic.clone()) else {
            return;
        };
        self.work = Work::Idle;
        let finished = mic.update(cx, |mic, cx| mic.stop(true, cx));
        hook::record_event("voices", "take stop");
        match finished {
            Ok(Some(finished)) => self.prepare(finished.path, true, cx),
            Ok(None) | Err(_) => {
                self.notice = Some("The recording could not be read. Record again.".into());
            }
        }
        cx.notify();
    }

    fn stop_hearing(&mut self) {
        if let Some(token) = self.hearing.take() {
            token.cancel();
        }
    }

    /// Ends the take and the work on it. A voice that is being made goes on.
    fn drop_work(&mut self, cx: &mut Context<Self>) {
        self.stop_hearing();
        if let (Work::Recording { .. }, Some(mic)) = (self.work, &self.mic) {
            let _ = mic.update(cx, |mic, cx| mic.stop(false, cx));
        }
        if self.work != Work::Making {
            self.jobs += 1;
            self.work = Work::Idle;
        }
        cx.notify();
    }

    /// Opens the system's file picker for the recording of a voice.
    pub fn choose_file(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let paths = crate::import::pick_files(cx).await;
            let _ = this.update(cx, |me, cx| {
                if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                    me.load_file(path, cx);
                }
            });
        })
        .detach();
    }

    /// Makes the audio file at `path` into the recording of the new voice.
    pub fn load_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.work != Work::Idle || self.page != Some(Page::Add) {
            return;
        }
        self.stop_clip(cx);
        hook::record_event("voices", "file chosen");
        self.prepare(path, false, cx);
    }

    /// Decodes and trims `path` on a worker thread. A take's file is deleted after.
    fn prepare(&mut self, path: PathBuf, take_file: bool, cx: &mut Context<Self>) {
        self.stop_hearing();
        self.jobs += 1;
        let job = self.jobs;
        self.work = Work::Preparing;
        self.notice = None;
        let messages = self.messages.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let result = Clip::read(&path);
            if take_file {
                let _ = std::fs::remove_file(&path);
            }
            let _ = messages.unbounded_send(Message::Prepared { job, result });
        }));
        if let Err(error) = spawned {
            log::warn!("the recording of a voice could not be read: {error}");
            self.work = Work::Idle;
            self.notice = Some("The recording could not be read. Try again.".into());
        }
        cx.notify();
    }

    /// Lets the speech model write down the words of the clip. Without a model, or when it hears
    /// nothing, the user types them.
    fn hear(&mut self, clip: Arc<Clip>) {
        let folder = match self.library.scratch(self.jobs) {
            Ok(folder) => folder,
            Err(error) => return log::warn!("the words of a voice are not written down: {error}"),
        };
        let token = Arc::new(CancelToken::default());
        let (job, messages) = (self.jobs, self.messages.clone());
        let (run, stop) = (Arc::clone(&self.hear), Arc::clone(&token));
        let spawned = (self.spawn)(Box::new(move || {
            let path = folder.join(CLIP_FILE);
            let words = clip.write(&path).ok().and_then(|()| {
                let spec = ImportSpec {
                    path: path.clone(),
                    language: None,
                    prompt: None,
                    translate: false,
                };
                match run(spec, Arc::new(|_| {}), stop) {
                    JobOutcome::Done(heard) => {
                        let text = strip_blank_markers(&heard.text).trim().to_owned();
                        (!text.is_empty()).then_some((text, heard.language))
                    }
                    JobOutcome::Cancelled => None,
                    JobOutcome::Failed(failure) => {
                        log::info!("no words for the voice: {}", failure.code);
                        None
                    }
                }
            });
            let _ = std::fs::remove_dir_all(&folder);
            let _ = messages.unbounded_send(Message::Heard { job, words });
        }));
        if spawned.is_ok() {
            self.hearing = Some(token);
        }
    }

    fn handle(&mut self, message: Message, cx: &mut Context<Self>) {
        match message {
            Message::Prepared { job, result } if job == self.jobs => {
                self.work = Work::Idle;
                match result {
                    Ok(clip) => {
                        self.notice = clip
                            .cut
                            .then(|| "The recording is long, so only its start is used.".into());
                        hook::record_event("voices", "clip ready");
                        let clip = Arc::new(clip);
                        self.clip = Some(Arc::clone(&clip));
                        // The words of the recording before are not those of this one.
                        if self.words.read(cx).value().as_ref() == self.heard.as_str() {
                            self.heard.clear();
                            self.set_words(String::new(), cx);
                        }
                        self.hear(clip);
                    }
                    Err(why) => {
                        hook::record_event("voices", "clip refused");
                        self.notice = Some(why);
                    }
                }
            }
            Message::Heard { job, words } if job == self.jobs => {
                self.hearing = None;
                // Words the user typed meanwhile stay.
                if let Some((text, language)) = words
                    && self.words.read(cx).value().trim().is_empty()
                {
                    if LANGUAGES.contains(&language.as_str()) {
                        self.language = language;
                    }
                    self.heard.clone_from(&text);
                    self.set_words(text, cx);
                    hook::record_event("voices", "words written");
                }
            }
            Message::Prepared { .. } | Message::Heard { .. } => {}
            Message::Made(made) => self.made(made, cx),
        }
        cx.notify();
    }

    /// Starts to make the voice from the recording, the words and the name.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.work != Work::Idle {
            return Err("The sheet is busy.".into());
        }
        let Some(clip) = self.clip.clone() else {
            return self.refuse("Record your voice or choose a file first.".into(), cx);
        };
        if let Some(row) = self.missing(cx).first() {
            let why = format!("{} is not downloaded yet.", row.entry.name);
            return self.refuse(why, cx);
        }
        let reference = match Reference::new(&self.words.read(cx).value(), &self.language) {
            Ok(reference) => reference,
            Err(why) => return self.refuse(why.to_owned(), cx),
        };
        let name = self.name.read(cx).value().to_string();
        if let Err(problem) = self.library.check_name(&name, None) {
            return self.refuse(problem.text().into(), cx);
        }
        self.stop_hearing();
        self.stop_clip(cx);
        let (library, make) = (self.library.clone(), Arc::clone(&self.make));
        let messages = self.messages.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let made = make_voice(&library, &make, &name, reference, &clip);
            let _ = messages.unbounded_send(Message::Made(made));
        }));
        if let Err(error) = spawned {
            return self.refuse(format!("The voice could not be made: {error}"), cx);
        }
        self.work = Work::Making;
        self.notice = None;
        hook::record_event("voices", "making");
        cx.notify();
        Ok(())
    }

    fn made(&mut self, made: Result<(VoiceEntry, u32), String>, cx: &mut Context<Self>) {
        self.work = Work::Idle;
        let (voice, warnings) = match made {
            Ok(made) => made,
            Err(why) => {
                log::warn!("VOICE_MAKE_FAILED {why}");
                hook::record_event("voices", "making failed");
                self.notice = Some(format!("The voice could not be made: {why}"));
                return;
            }
        };
        hook::record_event("voices", &format!("added {}", voice.id));
        self.clip = None;
        self.changed(cx);
        // A refusal shows in the notice row.
        let _ = self.choose(&voice.id, cx);
        if self.page.is_some() {
            self.turn_to(Page::List, cx);
        }
        self.notice = neutts::warning(warnings).map(str::to_owned);
    }

    /// The play button of the recording: plays it, or stops it.
    pub fn toggle_clip(&mut self, cx: &mut Context<Self>) {
        if self.player.is_some() {
            return self.stop_clip(cx);
        }
        let Some(clip) = &self.clip else {
            return;
        };
        let mut player = match Player::from_samples(neutts::SAMPLE_RATE, clip.samples.clone()) {
            Ok(player) if self.silent => player.silenced(),
            Ok(player) => player,
            Err(error) => {
                self.notice = Some(format!("The recording could not play: {error}"));
                cx.notify();
                return;
            }
        };
        player.play();
        self.player = Some(player);
        self.plays += 1;
        let play = self.plays;
        hook::record_event("voices", "play");
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PLAY_POLL).await;
                match this.update(cx, |me, cx| me.still_playing(play, cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn still_playing(&mut self, play: u64, cx: &mut Context<Self>) -> bool {
        let Some(player) = self.player.as_ref().filter(|_| play == self.plays) else {
            return false;
        };
        if player.is_playing() {
            return true;
        }
        if let Some(error) = player.error() {
            self.notice = Some(format!("The recording could not play: {error}"));
        }
        self.stop_clip(cx);
        false
    }

    fn stop_clip(&mut self, cx: &mut Context<Self>) {
        if self.player.take().is_some() {
            cx.notify();
        }
    }

    pub fn toggle_languages(&mut self, cx: &mut Context<Self>) {
        self.language_open = !self.language_open;
        cx.notify();
    }

    pub fn set_language(&mut self, code: &str, cx: &mut Context<Self>) {
        if LANGUAGES.contains(&code) {
            self.language = code.to_owned();
        }
        self.language_open = false;
        cx.notify();
    }

    /// Starts the download of a missing model. One with terms asks for access first.
    pub fn download(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(why) = self.models.update(cx, |models, cx| models.download(id, cx)) {
            self.notice = Some(why);
        }
        cx.notify();
    }

    /// Puts `name` in the name field of the new voice, as typing does.
    pub fn set_name(&mut self, name: String, cx: &mut Context<Self>) {
        let field = self.name.clone();
        self.in_window(cx, move |window, cx| {
            field.update(cx, |field, cx| field.set_value(name, window, cx));
        });
    }

    /// Puts `words` in the words of the new voice, as typing does.
    pub fn set_words(&mut self, words: String, cx: &mut Context<Self>) {
        let field = self.words.clone();
        self.in_window(cx, move |window, cx| {
            field.update(cx, |field, cx| field.set_value(words, window, cx));
        });
    }

    /// Runs `work` in the window once the update that is running ends. A press runs inside an
    /// update of the window, which cannot be entered again.
    fn in_window(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        let window = self.window;
        cx.defer(move |cx: &mut App| {
            // A Wayland reopen replaces the window this sheet was made in.
            let window = crate::main_window::handle(cx).unwrap_or(window);
            let _ = window.update(cx, |_, window, cx| work(window, cx));
        });
    }

    fn refuse<T>(&mut self, message: String, cx: &mut Context<Self>) -> Result<T, String> {
        self.notice = Some(message.clone());
        hook::record_event("voices", "refused");
        cx.notify();
        Err(message)
    }

    /// `hookctl state` section `voices`.
    pub fn state_json(&self, cx: &App) -> Value {
        let read = self.read.read(cx);
        json!({
            "sheet": self.page.map(Page::key),
            "voices": read.own_voices().iter().map(|voice| json!({
                "id": voice.id,
                "name": voice.name,
                "language": voice.reference.language,
                "words": voice.reference.transcript,
                "duration_ms": voice.duration_ms,
            })).collect::<Vec<_>>(),
            "used": read.used_own(),
            "work": match self.work {
                Work::Idle => json!({"state": "idle"}),
                Work::Recording { seconds } => json!({"state": "recording", "seconds": seconds}),
                Work::Preparing => json!({"state": "preparing"}),
                Work::Making => json!({"state": "making"}),
            },
            "clip": self.clip.as_ref().map(|clip| json!({
                "duration_ms": clip.duration_ms(),
                "cut": clip.cut,
            })),
            "hearing": self.hearing(),
            "words": self.words.read(cx).value().to_string(),
            "language": self.language,
            "name": self.name.read(cx).value().to_string(),
            "missing": self.missing(cx).iter().map(|row| row.entry.id.clone()).collect::<Vec<_>>(),
            "renaming": self.renaming,
            "deleting": self.deleting,
            "playing": self.playing_clip(),
            "sample": read.previewed_voice(),
            "notice": self.notice(cx),
            "can_record": self.can_record(),
        })
    }
}

/// Writes the recording, lets the worker make the voice from it, and puts it in the library. A
/// voice that fails leaves nothing behind.
fn make_voice(
    library: &Library,
    make: &Maker,
    name: &str,
    reference: Reference,
    clip: &Clip,
) -> Result<(VoiceEntry, u32), String> {
    let now = hushpen_store::time::now_unix_ms();
    let draft = library
        .begin(name, reference, clip.duration_ms(), now)
        .map_err(|error| error.to_string())?;
    clip.write(&draft.folder().join(CLIP_FILE))?;
    let warnings = make(draft.folder())?;
    let voice = draft.finish().map_err(|error| error.to_string())?;
    Ok((voice, warnings))
}

/// `French, 7 s, added 2026-05-15`.
pub fn detail(voice: &VoiceEntry) -> String {
    let added = crate::history::panel::when(i64::try_from(voice.created_ms).unwrap_or(0));
    let language = &voice.reference.language;
    format!(
        "{}, {} s, added {}",
        hushpen_core::language::name(language).unwrap_or(language),
        voice.duration_ms.div_ceil(1000),
        added.get(..10).unwrap_or(&added)
    )
}

/// The line under the recording row.
pub fn take_detail(work: Work, clip: Option<&Clip>) -> String {
    match (work, clip) {
        (Work::Recording { seconds }, _) => format!(
            "Speak now. {} s left, or press Stop",
            TAKE_SECONDS.saturating_sub(seconds)
        ),
        (Work::Preparing, _) => "Getting the recording ready\u{2026}".to_owned(),
        (Work::Making, _) => "Making the voice. This can take a minute".to_owned(),
        (Work::Idle, Some(clip)) => {
            format!("{} s of speech", clip.duration_ms().div_ceil(1000))
        }
        (Work::Idle, None) => "Say one or two sentences, 5 to 8 seconds".to_owned(),
    }
}
