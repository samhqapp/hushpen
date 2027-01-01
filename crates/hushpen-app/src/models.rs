//! The model library: which speech, cleanup, and voice models are on disk, which speech model is
//! the default, and the downloads, deletes, and hash checks behind the Models view.
//!
//! A model counts as downloaded only when every one of its files matches the pinned size and
//! sha256. Slow work (downloads, hashing) runs on worker threads. They send [`ModelEvent`]s into
//! a channel and one task on the main thread applies them, so the UI never waits on a download.

pub mod access;
mod details;
pub(crate) mod files;
mod helper;
mod in_use;
pub mod long_recordings;
mod order;
pub mod packs;
pub mod panel;
pub mod remote;
mod search;
pub mod sheet;
mod table;
mod talk_bar;

use crate::about::Opener;
use crate::engine_host::EngineHost;
use crate::hook;
use crate::net::download::{Failure, Outcome, Progress, Spec};
use crate::storage::Storage;
pub use details::SheetFocus;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::{AppContext as _, Context, Entity, FocusHandle};
use hushpen_core::catalog::{Catalog, Languages, ModelEntry, ModelKind};
#[cfg(test)]
use hushpen_core::error::{DOWNLOAD_FAILED, MODEL_HOST_BLOCKED};
use hushpen_core::error::{
    MODEL_ACCESS_NEEDED, MODEL_HASH_MISMATCH, MODEL_NO_SPACE, MODEL_OPEN_FAILED,
};
use hushpen_core::models::{self as policy, Completion, Downloads};
pub use hushpen_core::models::{ModelState, Notice, Retry};
use hushpen_store::model_files;
pub use remote::ModelsIntent;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SETTING: &str = "dictation.modelId";

/// How often a ready cleanup model's file is looked for again.
const PRESENCE_POLL: Duration = Duration::from_secs(1);

/// A partial download that nothing wrote to for this long is deleted at start-up.
const STALE_PARTIAL: Duration = Duration::from_secs(7 * 24 * 3600);

/// Runs slow work off the main thread. Tests queue it and run it on the test thread, because
/// the test scheduler refuses to be woken from another thread.
pub type Spawner = Rc<dyn Fn(Box<dyn FnOnce() + Send>) -> std::io::Result<()>>;

pub fn thread_spawner() -> Spawner {
    Rc::new(|work| {
        std::thread::Builder::new()
            .name("hushpen-models".into())
            .spawn(work)
            .map(drop)
    })
}

/// Runs one download. The real one talks to Hugging Face; tests pass a fake.
pub type Transfer =
    dyn Fn(&Spec, &AtomicBool, &mut dyn FnMut(Progress)) -> Result<Outcome, Failure> + Send + Sync;

/// What the library needs to know about the computer it runs on.
pub struct Machine {
    /// Opens a model's source page and its folder.
    pub opener: Rc<dyn Opener>,
    /// Whether this install can run a speaker model. Without it, none is offered.
    pub speakers: bool,
    /// Gets the add-on for long recordings. Without it, none is offered.
    pub long_recordings: Option<Arc<long_recordings::Fetch>>,
}

/// The slots of [`Row::focus`].
pub(crate) const PRIMARY: usize = 0;
pub(crate) const SET_DEFAULT: usize = 1;
pub(crate) const DELETE: usize = 2;
pub(crate) const INFO: usize = 3;

pub struct Row {
    pub entry: ModelEntry,
    pub state: ModelState,
    /// The download in progress replaces an earlier version of the model's files, which the
    /// app started on its own. The row shows Updating, never a failure.
    pub updating: bool,
    /// Download or Cancel, Set as default, Delete, and the details button: see [`PRIMARY`] and
    /// the others.
    pub(crate) focus: [FocusHandle; 4],
}

pub enum ModelEvent {
    Progress {
        id: String,
        job: u64,
        step: Progress,
    },
    Finished {
        id: String,
        job: u64,
        result: Result<Outcome, Failure>,
    },
    Verified {
        id: String,
        ready: bool,
    },
    /// An answer from a paired server, or the end of a probe for the device picker.
    Remote {
        device: String,
        step: remote::RemoteStep,
    },
}

pub struct Models {
    storage: Rc<Storage>,
    opener: Rc<dyn Opener>,
    transfer: Arc<Transfer>,
    long_recordings: Option<Arc<long_recordings::Fetch>>,
    spawn: Spawner,
    engine: Option<Rc<EngineHost>>,
    events: UnboundedSender<ModelEvent>,
    /// In [`ModelKind`] order: speech, then cleanup, then voice.
    rows: Vec<Row>,
    notice: Option<Notice>,
    downloads: Downloads,
    cancels: HashMap<String, Arc<files::Download>>,
    /// The row whose details sheet is open.
    details: Option<usize>,
    pub(crate) sheet_focus: SheetFocus,
    access: access::Access,
    search: search::Search,
    picker: remote::Picker,
    /// The device picker: its button, then its options; see [`remote::PICKER_SLOTS`].
    pub(crate) picker_focus: Vec<FocusHandle>,
    in_use: in_use::InUse,
    packs: packs::Packs,
    /// The column names of every table, [`order::HEADS`] for each kind.
    heads: Vec<FocusHandle>,
    /// The two choices of the model helper: what matters more, and RAM.
    helper_focus: [FocusHandle; 2],
    talk_bar: Entity<talk_bar::TalkBar>,
    /// When the last answer changed, so rows may be on the way to a new place.
    answered: Option<Instant>,
}

impl Models {
    pub fn new(
        storage: Rc<Storage>,
        catalog: &'static Catalog,
        machine: Machine,
        transfer: Arc<Transfer>,
        spawn: Spawner,
        engine: Option<Rc<EngineHost>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (events, queue) = unbounded();
        cx.spawn(async move |this, cx| {
            let mut queue = queue;
            while let Some(event) = queue.next().await {
                if this
                    .update(cx, |models, cx| models.handle(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PRESENCE_POLL).await;
                if this
                    .update(cx, |models, cx| models.refresh_llm_presence(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(in_use::SAMPLE).await;
                if this
                    .update(cx, |models, cx| models.sample_in_use(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let swept = model_files::sweep_partials(&storage.data.downloads_dir(), STALE_PARTIAL);
        if swept > 0 {
            log::info!("MODELS_SWEPT removed {swept} partial downloads older than 7 days");
        }
        sweep_retired_llm(&storage.data.llm_models_dir());
        sweep_retired_speech(&storage, catalog);
        sweep_retired_voice_files(&storage.data.tts_models_dir());
        let offered = catalog.offered_llm();
        let add_on = machine
            .long_recordings
            .as_ref()
            .map(|_| long_recordings::entry());
        let rows = speech_order(catalog)
            .into_iter()
            .chain(&add_on)
            .chain(offered)
            .chain(&catalog.voice)
            .chain(&catalog.voice_extras)
            .chain(catalog.speakers.iter().filter(|_| machine.speakers))
            .map(|entry| Row {
                entry: entry.clone(),
                state: ModelState::NotDownloaded,
                updating: false,
                focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            })
            .collect();
        let mut models = Self {
            in_use: in_use::InUse::new(&storage.settings, cx),
            storage,
            opener: machine.opener,
            transfer,
            long_recordings: machine.long_recordings,
            spawn,
            engine,
            events,
            rows,
            notice: None,
            downloads: Downloads::default(),
            cancels: HashMap::new(),
            details: None,
            sheet_focus: SheetFocus::new(cx),
            access: access::Access::new(cx),
            search: search::Search::default(),
            picker: remote::Picker::default(),
            picker_focus: (0..remote::PICKER_SLOTS)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            packs: packs::Packs::new(cx),
            heads: (0..ModelKind::ALL.len() * order::HEADS)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            helper_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            talk_bar: {
                let models = cx.weak_entity();
                cx.new(|cx| talk_bar::TalkBar::new(models, cx))
            },
            answered: None,
        };
        for id in models.scan() {
            models.update_files(&id, cx);
        }
        models.load_active();
        models
    }

    /// Downloads the changed files of a model whose files on disk are an earlier pin. Only the
    /// files that do not match the current pin are fetched; the others are kept.
    fn update_files(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.rows[index].updating = true;
        hook::record_event("models", &format!("update {id}"));
        if let Err(error) = self.download(id, cx) {
            self.rows[index].updating = false;
            log::warn!("MODELS_UPDATE could not start the update of {id}: {error}");
        }
    }

    /// The Models view opened. An update that stopped on the network starts again, unless one
    /// is running for that model or its files changed since.
    pub fn opened(&mut self, cx: &mut Context<Self>) {
        for id in self.downloads.retry_updates() {
            let Some(index) = self.index_of(&id) else {
                continue;
            };
            let entry = &self.rows[index].entry;
            if !self.downloads.can_retry(
                &id,
                self.rows[index].state,
                files::is_update(&files::folder(&self.storage.data, entry), entry),
            ) {
                continue;
            }
            self.update_files(&id, cx);
        }
    }

    /// Every model, in the order of the Models view.
    pub fn all_rows(&self) -> &[Row] {
        &self.rows
    }

    /// The models of one kind. Their place in [`Self::all_rows`] starts at the first index.
    pub fn of_kind(&self, kind: ModelKind) -> (usize, &[Row]) {
        let start = self.rows.partition_point(|row| row.entry.kind < kind);
        let end = self.rows.partition_point(|row| row.entry.kind <= kind);
        (start, &self.rows[start..end])
    }

    /// The file of the speaker model, once it is downloaded and verified.
    pub fn speaker_model(&self) -> Option<std::path::PathBuf> {
        let (_, rows) = self.of_kind(ModelKind::Speakers);
        let row = rows.iter().find(|row| row.state == ModelState::Ready)?;
        files::paths(&self.storage.data, &row.entry)
            .next()
            .map(|(_, path)| path)
    }

    /// The speech models.
    pub fn rows(&self) -> &[Row] {
        self.of_kind(ModelKind::Speech).1
    }

    /// The cleanup models this computer is offered, which Settings > Cleanup also lists.
    pub fn llm_rows(&self) -> &[Row] {
        self.of_kind(ModelKind::Cleanup).1
    }

    /// A cleanup model file that someone deleted while the app runs shows as not downloaded,
    /// so Settings can offer the download again.
    fn refresh_llm_presence(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        for row in &mut self.rows {
            if row.entry.kind == ModelKind::Cleanup
                && row.state == ModelState::Ready
                && !files::paths(&self.storage.data, &row.entry).all(|(_, path)| path.is_file())
            {
                row.state = ModelState::NotDownloaded;
                hook::record_event("models", &format!("missing {}", row.entry.id));
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// The state of a cleanup model.
    pub fn llm_state(&self, id: &str) -> Option<ModelState> {
        self.llm_rows()
            .iter()
            .find(|row| row.entry.id == id)
            .map(|row| row.state)
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// The id of the chosen default speech model, or empty when none is chosen.
    pub fn active(&self) -> String {
        self.storage
            .settings
            .get(SETTING)
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// The id of the default speech model, which a dictation uses: the chosen model, or the
    /// catalog default while none is chosen.
    pub fn effective(&self) -> String {
        let chosen = self.active();
        let default = self
            .rows()
            .iter()
            .find(|row| row.entry.default)
            .map(|row| row.entry.id.as_str());
        let id = policy::effective(&chosen, default);
        // The dictation language picks the TinyASR pack.
        if self.row(id).is_some_and(|row| row.entry.is_tinyasr())
            && let Some(pack) = hushpen_engine::speech_choice(&chosen, &self.language())
        {
            return pack.id.clone();
        }
        id.to_owned()
    }

    fn language(&self) -> String {
        self.storage
            .settings
            .get("dictation.language")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| hushpen_core::language::AUTO.to_owned())
    }

    /// Whether the model step of onboarding lists `row`. There are many TinyASR packs, so it lists
    /// the default, the ones for the languages of this computer, and the ones on disk.
    pub(crate) fn listed(&self, row: &Row) -> bool {
        !row.entry.is_tinyasr()
            || row.entry.default
            || row.state != ModelState::NotDownloaded
            || row.entry.id == self.effective()
            || hushpen_engine::preferred_languages()
                .iter()
                .any(|code| row.entry.supports_language(code))
    }

    /// The id of the cleanup model a dictation uses: `None` while AI cleanup is off or goes to an
    /// endpoint. Like Settings, an unknown or retired choice falls back to the first offered.
    pub fn active_cleanup(&self) -> Option<String> {
        let endpoint = self
            .storage
            .settings
            .get("cleanup.llm.provider")
            .is_some_and(|provider| provider.as_str() == Some("endpoint"));
        if !self.cleanup_on() || endpoint {
            return None;
        }
        self.chosen_cleanup().map(|row| row.entry.id.clone())
    }

    fn cleanup_on(&self) -> bool {
        self.storage
            .settings
            .get("cleanup.llm.enabled")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }

    /// The cleanup model of this computer that AI cleanup uses when it is on.
    pub(crate) fn chosen_cleanup(&self) -> Option<&Row> {
        let settings = &self.storage.settings;
        let chosen = settings
            .get("cleanup.llm.modelId")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let chosen = chosen.trim();
        // A retired model was a generative one: its choice stays with a generative model.
        let chosen = if hushpen_core::catalog::RETIRED_LLM.contains(&chosen) {
            hushpen_core::catalog::LLM_CLEANUP
        } else {
            chosen
        };
        let offered = self.llm_rows();
        offered
            .iter()
            .find(|row| row.entry.id == chosen)
            .or_else(|| offered.first())
    }

    /// The effective model, once its file is verified. Home records only with this.
    pub fn usable(&self) -> Option<&Row> {
        let id = self.effective();
        self.rows()
            .iter()
            .find(|row| row.entry.id == id)
            .filter(|row| row.state == ModelState::Ready)
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.index_of(id).map(|index| &self.rows[index])
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.entry.id == id)
    }

    fn index_or_err(&self, id: &str) -> Result<usize, String> {
        self.index_of(id)
            .ok_or_else(|| format!("no model with id '{id}'"))
    }

    pub fn handle(&mut self, event: ModelEvent, cx: &mut Context<Self>) {
        match event {
            ModelEvent::Progress { id, job, step } => {
                if !self.downloads.progress(&id, job) {
                    return;
                }
                if let Some(index) = self.index_of(&id) {
                    self.rows[index].state = match step {
                        Progress::Bytes { done, total } => ModelState::Downloading { done, total },
                        Progress::Verifying => ModelState::Verifying,
                    };
                    cx.notify();
                }
            }
            ModelEvent::Finished { id, job, result } => self.finished(&id, job, result, cx),
            ModelEvent::Remote { device, step } => self.remote_event(device, step, cx),
            ModelEvent::Verified { id, ready } => {
                if let Some(index) = self.index_of(&id)
                    && let Some(state) = self.downloads.verified(&id, self.rows[index].state, ready)
                {
                    self.rows[index].state = state;
                    if state == ModelState::Failed {
                        let message = failure_text(&self.rows[index].entry);
                        self.set_notice(MODEL_HASH_MISMATCH, message);
                        self.offer_retry(&id);
                    }
                    hook::record_event("models", &format!("verified {id} ready={ready}"));
                    self.load_active();
                    cx.notify();
                }
            }
        }
    }

    fn finished(
        &mut self,
        id: &str,
        job: u64,
        result: Result<Outcome, Failure>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let result = if self.downloads.progress(id, job)
            && let Some(download) = self.cancels.get(id)
        {
            let result = match result {
                Ok(Outcome::Done) => download.install().map(|()| Outcome::Done),
                other => other,
            };
            if download.updating() {
                match &result {
                    Ok(Outcome::Done) => self.storage.voice_models.replaced(&download.folder),
                    Err(failure)
                        if matches!(failure.code, MODEL_HASH_MISMATCH | MODEL_OPEN_FAILED) =>
                    {
                        files::reject(&download.folder, &self.rows[index].entry);
                        log::warn!("MODELS_UPDATE {id}: {}", failure.detail);
                    }
                    _ => {}
                }
            }
            result
        } else {
            result
        };
        let completion = match &result {
            Ok(Outcome::Done) => Completion::Done,
            Ok(Outcome::Cancelled) => Completion::Cancelled,
            Err(failure) => Completion::Failed(failure.code),
        };
        let Some(done) = self.downloads.finished(
            id,
            job,
            completion,
            self.rows[index].updating,
            &self.rows[index].entry.name,
        ) else {
            return;
        };
        self.storage.voice_models.set_updating(id, false);
        if let Some(download) = self.cancels.remove(id)
            && done.remove_files
        {
            download.discard();
            if self.rows[index].entry.kind == ModelKind::SpeechExtra
                && let Err(error) = files::remove(&self.storage.data, &self.rows[index].entry)
            {
                log::warn!("MODELS_CANCEL could not remove {id}: {error}");
            }
        }
        self.rows[index].updating = false;
        if let Some(state) = done.state {
            self.rows[index].state = state;
            match completion {
                Completion::Done => hook::record_event("models", &format!("downloaded {id}")),
                Completion::Failed(code) => {
                    hook::record_event("models", &format!("failed {id} {code}"))
                }
                Completion::Cancelled => {}
            }
        }
        if done.clear_notice {
            self.notice = None;
        }
        if completion == Completion::Failed(MODEL_ACCESS_NEEDED) && done.state.is_some() {
            // The sheet says what to do, so no notice repeats it.
            self.ask_access(id, true, cx);
        } else if let Some(notice) = done.notice {
            self.notice = Some(notice);
            self.offer_retry(id);
        }
        if done.adopt {
            self.adopt(index);
        }
        if done.load {
            self.load_active();
        }
        if done.restart {
            self.rows[index].state = ModelState::NotDownloaded;
            let _ = self.download(id, cx);
        }
        cx.notify();
    }

    fn set_notice(&mut self, code: &'static str, message: String) {
        self.notice = Some(Notice {
            code,
            message,
            retry: None,
        });
    }

    /// Puts Try Again on the notice: it downloads `id` on this computer.
    fn offer_retry(&mut self, id: &str) {
        if let Some(notice) = &mut self.notice {
            notice.retry = Some(Retry {
                id: id.to_owned(),
                server: false,
            });
        }
    }

    pub fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    /// Try Again on a failed download. A download that is refused again shows why.
    pub fn retry_download(&mut self, cx: &mut Context<Self>) {
        let Some(retry) = self.notice.take().and_then(|notice| notice.retry) else {
            return;
        };
        let done = match (retry.server, self.remote().is_some()) {
            (false, _) => self.download(&retry.id, cx),
            (true, true) => self.remote_download(&retry.id, cx),
            (true, false) => Ok(()),
        };
        if let Err(error) = done
            && self.notice.is_none()
        {
            self.set_notice("MODEL_ACTION_FAILED", error);
        }
        cx.notify();
    }

    /// A speech model that just finished downloading becomes the default while no other model
    /// can be: none is downloaded, or the default failed its check or is gone. So the first
    /// download is the default at once.
    fn adopt(&mut self, index: usize) {
        let row = &self.rows[index];
        let id = row.entry.id.clone();
        let default = self.effective();
        if !policy::should_adopt(
            row.entry.kind,
            &id,
            &self.active(),
            &default,
            self.rows()
                .iter()
                .map(|other| (other.entry.id.as_str(), other.state, other.updating)),
        ) {
            return;
        }
        match self.storage.settings.set(SETTING, json!(id)) {
            Ok(()) => hook::record_event("models", &format!("default {id}")),
            Err(error) => log::warn!("MODELS_DEFAULT could not make {id} the default: {error}"),
        }
    }

    /// The default was deleted: the first other downloaded speech model becomes the default, or
    /// none is chosen while no other is downloaded.
    fn move_default(&mut self, deleted: &str) {
        let next = policy::replacement(
            deleted,
            self.rows()
                .iter()
                .map(|row| (row.entry.id.as_str(), row.state)),
        )
        .map(str::to_owned);
        match self
            .storage
            .settings
            .set(SETTING, json!(next.clone().unwrap_or_default()))
        {
            Ok(()) => hook::record_event(
                "models",
                &format!("default {}", next.as_deref().unwrap_or("none")),
            ),
            Err(error) => log::warn!("MODELS_DEFAULT could not move the default: {error}"),
        }
        self.load_active();
    }

    /// Loads the active model into the engine, but only once its file is verified. The engine
    /// starts with no model so that a changed file is never loaded.
    pub(crate) fn load_active(&self) {
        if let (true, Some(engine)) = (self.usable().is_some(), &self.engine) {
            engine.apply_settings(&self.storage.settings.values());
        }
    }

    /// Starts a download, or resumes the partial files of an earlier try. Refused when the disk
    /// has less room than the download and runtime copy, plus 10%. A model with terms opens the access
    /// sheet first while no token is saved.
    pub fn download(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let index = self.index_or_err(id)?;
        self.rows[index].state.download(id)?;
        if self.waits_for_its_model(&self.rows[index]) {
            return Err(self.what_it_waits_for());
        }
        let entry = self.rows[index].entry.clone();
        if let Some(state) = self.downloads.queue_restart(id, entry.bytes()) {
            self.rows[index].state = state;
            cx.notify();
            return Ok(());
        }
        if entry.gated && !self.has_token() {
            self.ask_access(id, false, cx);
            return Ok(());
        }
        let specs = files::missing_specs(&self.storage.data, &entry);
        let folder = files::folder(&self.storage.data, &entry);
        let updating = files::is_update(&folder, &entry);
        let needed = files::required_space(&entry, &specs);
        let free = model_files::free_bytes(self.storage.data.root())
            .map_err(|error| format!("cannot check model storage: {error}"))?;
        if !model_files::has_room(free, needed) {
            if updating {
                files::reject(&folder, &entry);
            }
            self.set_notice(MODEL_NO_SPACE, no_space_text(&entry.name, needed, free));
            self.offer_retry(id);
            hook::record_event("models", &format!("no space {id}"));
            cx.notify();
            return Err(format!("{MODEL_NO_SPACE}: {id} needs {needed} bytes"));
        }
        let number = self.downloads.next_job();
        let total = specs.iter().map(|spec| spec.bytes).sum();
        // The add-on puts its own files in place, so there is nothing to fetch the usual way.
        let add_on = self
            .long_recordings
            .clone()
            .filter(|_| entry.kind == ModelKind::SpeechExtra);
        let specs = if add_on.is_some() { Vec::new() } else { specs };
        let data = self.storage.data.clone();
        let download = Arc::new(
            files::Download::new(folder, specs, updating)
                .map_err(|error| format!("cannot prepare model download: {error}"))?,
        );
        let voices = Arc::clone(&self.storage.voice_models);
        let (events, transfer, worker) = (
            self.events.clone(),
            Arc::clone(&self.transfer),
            Arc::clone(&download),
        );
        let model = id.to_owned();
        (self.spawn)(Box::new(move || {
            let mut report = |step| {
                let _ = events.unbounded_send(ModelEvent::Progress {
                    id: model.clone(),
                    job: number,
                    step,
                });
            };
            let result = match add_on {
                Some(fetch) => long_recordings::run(&*fetch, &data, &worker.cancel, &mut report),
                None => worker.run(&entry, &*transfer, &mut report, |dir| {
                    voices.check_kokoro(dir)
                }),
            };
            let _ = events.unbounded_send(ModelEvent::Finished {
                id: model,
                job: number,
                result,
            });
        }))
        .map_err(|error| format!("could not start the download: {error}"))?;
        self.rows[index].state = self.downloads.started(id, number, total);
        self.storage.voice_models.set_updating(id, updating);
        self.cancels.insert(id.to_owned(), download);
        self.notice = None;
        hook::record_event("models", &format!("download {id}"));
        cx.notify();
        Ok(())
    }

    /// Stops a download. The model shows as not downloaded at once; the worker removes the
    /// partial file as soon as it sees the flag. The add-on for long recordings keeps its
    /// partial files, so the next try goes on from there.
    pub fn cancel(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let index = self.index_or_err(id)?;
        self.rows[index].state = self.downloads.cancel(id)?;
        if let Some(download) = self.cancels.get(id) {
            download.cancel.store(true, Ordering::Relaxed);
        }
        if self.rows[index].entry.kind == ModelKind::SpeechExtra {
            hushpen_store::parakeet_encoder::cancel(&self.storage.data);
        }
        self.storage.voice_models.set_updating(id, false);
        self.rows[index].updating = false;
        self.notice = None;
        hook::record_event("models", &format!("cancel {id}"));
        cx.notify();
        Ok(())
    }

    /// Deletes the files and their stamps. Deleting the default speech model makes another
    /// downloaded one the default, and the add-ons of a model go with it.
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let index = self.index_or_err(id)?;
        self.rows[index].state.delete(id)?;
        let extras: Vec<(String, ModelState)> = self
            .rows
            .iter()
            .filter(|row| match row.entry.kind {
                ModelKind::SpeechExtra => id == hushpen_core::catalog::SPEECH_DEFAULT,
                ModelKind::VoiceExtra => row.entry.id != id && row.entry.voice_folder() == id,
                _ => false,
            })
            .map(|row| (row.entry.id.clone(), row.state))
            .collect();
        for (extra, state) in extras {
            match state {
                ModelState::Downloading { .. } => self.cancel(&extra, cx)?,
                ModelState::Ready | ModelState::Failed => self.delete(&extra, cx)?,
                ModelState::NotDownloaded | ModelState::Verifying => {}
            }
        }
        files::remove(&self.storage.data, &self.rows[index].entry)
            .map_err(|error| format!("could not delete {id}: {error}"))?;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if id == hushpen_core::catalog::SPEECH_NANO
            && let Some(engine) = &self.engine
        {
            engine.forget_deleted(id);
        }
        self.rows[index].state = ModelState::NotDownloaded;
        self.notice = None;
        hook::record_event("models", &format!("delete {id}"));
        if policy::deletes_default(self.rows[index].entry.kind, id, &self.effective()) {
            self.move_default(id);
        }
        cx.notify();
        Ok(())
    }

    /// Makes `id` the default speech model, which the next dictation uses. Only a verified
    /// speech model can be chosen.
    pub fn select(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let index = self.index_or_err(id)?;
        let name = self.rows[index].entry.name.clone();
        if let Err(error) = self.rows[index]
            .state
            .select(id, self.rows[index].entry.kind)
        {
            if let Some(notice) = self.rows[index]
                .state
                .selection_notice(self.rows[index].entry.kind, &name)
            {
                self.notice = Some(notice);
                cx.notify();
            }
            return Err(error);
        }
        self.storage
            .settings
            .set(SETTING, json!(id))
            .map_err(|error| error.to_string())?;
        self.load_active();
        self.notice = None;
        hook::record_event("models", &format!("select {id}"));
        cx.notify();
        Ok(())
    }

    // Download progress and remote rows keep their catalog sizes. Only the
    // installed local model owns the extra files in this data folder.
    fn local_bytes(&self, row: &Row) -> u64 {
        let bytes = row.entry.bytes();
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if row.entry.id == hushpen_core::catalog::SPEECH_NANO && row.state == ModelState::Ready {
            return bytes
                .saturating_add(hushpen_store::nano_cache::bytes(self.storage.data.root()));
        }
        bytes
    }

    fn display_bytes(&self, row: &Row) -> u64 {
        if self.remote().is_some() {
            row.entry.bytes()
        } else {
            self.local_bytes(row)
        }
    }

    pub fn state_json(&self) -> Value {
        let active = self.effective();
        let list = |kind: ModelKind| {
            self.of_kind(kind)
                .1
                .iter()
                .map(|row| {
                    json!({
                        "id": row.entry.id,
                        "name": row.entry.name,
                        "bytes": self.local_bytes(row),
                        "languages": match row.entry.languages {
                            Languages::Multilingual => "multilingual",
                            Languages::English => "english",
                            Languages::European => "european",
                            Languages::Cohere => "cohere",
                            Languages::NeuTts => "neutts",
                            Languages::Japanese => "japanese",
                            Languages::TinyAsr(_) => "tinyasr",
                        },
                        "gated": row.entry.gated,
                        "state": row.state.key(),
                        "updating": row.updating,
                        "progress": row.state.percent(),
                        "active": kind == ModelKind::Speech && row.entry.id == active,
                        "default": row.entry.default,
                        "new": row.entry.new,
                        "files": row.entry.files.iter().map(|f| &f.file).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>()
        };
        json!({
            "active": active,
            "notice": self.notice.as_ref().map(|notice| json!({
                "code": notice.code,
                "message": notice.message,
            })),
            "details": self.details().map(|row| row.entry.id.clone()),
            "query": self.search.query,
            "sort": self.sort().key(),
            "helper": self.answers_json(),
            "packs": self.packs.state_json(),
            "models": list(ModelKind::Speech),
            "speech_extras": list(ModelKind::SpeechExtra),
            "llm_models": list(ModelKind::Cleanup),
            "access": self.access_model(),
            "has_token": self.has_token(),
            "voice_models": list(ModelKind::Voice),
            "voice_extras": list(ModelKind::VoiceExtra),
            "speaker_models": list(ModelKind::Speakers),
        })
    }
}

/// The speech rows in view order (owner, 2026-12-10): the catalog default, then the
/// new ones, then the rest, each from the smallest download up. Only the catalog decides it,
/// so a download, delete, or new default never moves a row.
fn speech_order(catalog: &Catalog) -> Vec<&ModelEntry> {
    let mut entries: Vec<_> = catalog.whisper.iter().collect();
    entries.sort_by_key(|entry| {
        let rank = if entry.default {
            0
        } else if entry.new {
            1
        } else {
            2
        };
        (rank, entry.bytes())
    });
    entries
}

/// Deletes the files of cleanup models an earlier version offered, such as Gemma 4 E2B (3.1 GB).
/// Only `<id>.gguf` and its stamp go; nothing else in the folder is touched.
fn sweep_retired_llm(dir: &std::path::Path) {
    for id in hushpen_core::catalog::RETIRED_LLM {
        let path = dir.join(format!("{id}.gguf"));
        if !path.exists() {
            continue;
        }
        match model_files::remove(&path) {
            Ok(()) => log::info!("MODELS_RETIRED removed {id}.gguf"),
            Err(error) => log::warn!("MODELS_RETIRED could not remove {id}.gguf: {error}"),
        }
    }
}

/// Deletes the Kokoro files an earlier version downloaded and nothing reads now, such as
/// sherpa-onnx's lexicon (6 MB). The model's other files stay, so it needs no new download.
fn sweep_retired_voice_files(dir: &std::path::Path) {
    use hushpen_core::kokoro;

    for name in kokoro::RETIRED_FILES {
        let path = dir.join(kokoro::MODEL_ID).join(name);
        if !path.exists() && !model_files::stamp_path(&path).exists() {
            continue;
        }
        match model_files::remove(&path) {
            Ok(()) => log::info!("MODELS_RETIRED removed {name}"),
            Err(error) => log::warn!("MODELS_RETIRED could not remove {name}: {error}"),
        }
    }
}

/// Moves a retired selection before the engine loads, then removes only its known model files.
fn sweep_retired_speech(storage: &Storage, catalog: &Catalog) {
    use hushpen_core::catalog::RETIRED_SPEECH;

    let selected = storage
        .settings
        .get(SETTING)
        .and_then(|v| v.as_str().map(str::to_owned));
    if selected
        .as_deref()
        .is_some_and(|id| RETIRED_SPEECH.contains(&id) && catalog.whisper(id).is_none())
        // A retired choice means an existing install, which keeps Parakeet v3 (settings schema 6).
        && let Some(default) = catalog
            .whisper(hushpen_core::catalog::SPEECH_DEFAULT)
            .or_else(|| catalog.default_whisper())
        && let Err(error) = storage.settings.set(SETTING, json!(default.id))
    {
        log::warn!("MODELS_RETIRED could not replace speech selection: {error}");
        return;
    }
    for id in RETIRED_SPEECH {
        if catalog.whisper(id).is_some() {
            continue;
        }
        let path = storage
            .data
            .whisper_models_dir()
            .join(format!("ggml-{id}.bin"));
        if path.exists() || model_files::stamp_path(&path).exists() {
            match model_files::remove(&path) {
                Ok(()) => log::info!("MODELS_RETIRED removed ggml-{id}.bin"),
                Err(error) => log::warn!("MODELS_RETIRED could not remove ggml-{id}.bin: {error}"),
            }
        }
    }
}

/// What a failed row says. The view notice shows the full text.
pub fn failure_text(entry: &ModelEntry) -> String {
    format!(
        "The file of {} on this computer does not match the expected {} download, so Hushpen does not use it. Download it again.",
        entry.name,
        panel::format_size(entry.bytes())
    )
}

fn no_space_text(name: &str, needed: u64, free: u64) -> String {
    format!(
        "{name} needs {} of free disk space, plus 10% to spare. Only {} is free.",
        panel::format_size(needed),
        panel::format_size(free)
    )
}

/// The transfer the app uses: Hugging Face only, over the real HTTP client. Only the files of a
/// model with terms are fetched with the user's token; every other download stays anonymous.
pub fn production_transfer(secrets: Arc<hushpen_store::secrets::Secrets>) -> Arc<Transfer> {
    use crate::net::download::Downloader;
    use crate::net::fetch::UreqFetcher;
    use crate::net::policy::Policy;
    let policy = Policy::model_download();
    let downloader = move |token: Option<String>| {
        Downloader::new(policy, Box::new(UreqFetcher::with_token(&policy, token)))
            .with_observer(crate::net::record)
    };
    let anonymous = downloader(None);
    Arc::new(move |spec, cancel, progress| {
        let gated = hushpen_core::catalog::embedded()
            .models()
            .any(|entry| entry.gated && entry.files.iter().any(|file| file.url == spec.url));
        if gated {
            downloader(secrets.hugging_face_token()).run(spec, cancel, progress)
        } else {
            anonymous.run(spec, cancel, progress)
        }
    })
}

/// What a test's library asked to open.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Opened(pub std::cell::RefCell<Vec<String>>);

#[cfg(test)]
impl Opener for Opened {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.0.borrow_mut().push(url.to_owned());
        Ok(())
    }

    fn open_path(&self, path: &std::path::Path) -> Result<(), String> {
        self.0.borrow_mut().push(path.display().to_string());
        Ok(())
    }
}

#[cfg(test)]
impl Machine {
    /// A computer whose opener only records.
    pub(crate) fn test() -> Self {
        Self {
            opener: Rc::new(Opened::default()),
            speakers: true,
            long_recordings: None,
        }
    }
}

#[cfg(test)]
mod llm_tests;
#[cfg(test)]
mod sheet_tests;
#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_tests;
