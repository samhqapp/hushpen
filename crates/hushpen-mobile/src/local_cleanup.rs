use crate::cancels::{Cancels, Watch};
use crate::clean_pieces::{PART_CHARS, PIECE_CHARS, clean_pieces, in_pieces};
use crate::system_llm::{edit_max_tokens, edited, result, rule_text, tuned};
use crate::{CleanupOptions, CleanupResult, MobileError, lock};
use hushpen_core::catalog::{self, LLM_CLEANUP, LLM_EDIT, ModelKind};
use hushpen_core::cleanup::{guard, outcome::Outcome};
use hushpen_core::error::LLM_PROMPT_TOO_LONG;
use hushpen_core::idle::Idle;
use hushpen_core::language;
use hushpen_core::llm_prompt::{Profile, PromptFamily, Target, Tuned, cleanup_prompt};
use hushpen_engine::{EngineLog, InProcess, Link, LlmClient, LlmOutcome, LlmSpec, LlmWork, Timing};
use hushpen_llm::{backend::Backend, server::ServerConfig};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

/// How long a cleanup waits for the one before it.
const BUSY_TIMEOUT: Duration = Duration::from_secs(3);
const LOAD_TIMEOUT: Duration = Duration::from_secs(120);
const JOB_TIMEOUT: Duration = Duration::from_secs(30);
/// The most that one piece gets on a phone that has shown itself to be slow.
const SLOW_JOB_TIMEOUT: Duration = Duration::from_secs(90);
/// The time that one piece of a dictation should take: half of what it gets.
const PIECE_AIM: Duration = Duration::from_secs(15);
/// Microseconds for each character before this phone has shown its own pace: 300 characters in 15 s,
/// as S1-mini took on two threads without a graphics chip.
const FIRST_PACE: u64 = 50_000;
/// A shorter text is mostly the start of the model, and says little about the pace.
const PACE_CHARS: u32 = 100;

/// The most timings that wait for [`LocalCleanup::timings`].
const TIMINGS: usize = 64;

/// How long the model worked on one piece. Numbers only, never the text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupTiming {
    /// Until the model was in memory. Zero when it was there already.
    pub load_ms: u64,
    /// From the piece to its answer.
    pub ms: u64,
    pub characters: u32,
    /// How many tokens the model read and wrote. Zero when it did not finish.
    pub read: u32,
    pub written: u32,
    pub threads: u32,
    pub outcome: String,
}

#[derive(uniffi::Object)]
pub struct LocalCleanup {
    data: PathBuf,
    memory: u64,
    budget: AtomicU64,
    model: Mutex<Option<String>>,
    english: AtomicBool,
    client: LlmClient,
    operation: Mutex<()>,
    holders: AtomicUsize,
    cancels: Cancels,
    timings: Mutex<Vec<CleanupTiming>>,
    /// Microseconds that each model took for one character, since the app started.
    paces: Mutex<HashMap<&'static str, u64>>,
}

#[uniffi::export]
impl LocalCleanup {
    #[uniffi::constructor]
    pub fn new(data_dir: String, physical_memory_bytes: u64) -> Result<Arc<Self>, MobileError> {
        Self::with_backend(data_dir, physical_memory_bytes, || {
            hushpen_llm::llama::LlamaRuntime::init()
                .map(|runtime| Arc::new(runtime) as Arc<dyn Backend>)
                .inspect_err(|problem| log::error!("LOCAL_CLEANUP_INIT_FAILED {problem}"))
                .ok()
        })
    }

    /// Selects a model without loading its weights.
    pub fn set_model(&self, model_id: String) -> Result<(), MobileError> {
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| MobileError::failed("cleanup engine is busy"))?;
        self.entry(&model_id)?;
        self.client.unload();
        *lock(&self.model) = Some(model_id);
        Ok(())
    }

    /// Keep English-only correction off when the person dictates in another language.
    pub fn set_english(&self, english: bool) {
        self.english.store(english, Ordering::Release);
    }

    /// The native app refreshes this limit before a cleanup or server job.
    pub fn set_memory_budget(&self, bytes: u64) {
        self.budget.store(bytes, Ordering::Release);
    }

    pub fn available(&self) -> bool {
        self.ready()
            && lock(&self.model)
                .as_deref()
                .is_some_and(|id| self.has_memory(id))
    }

    pub fn ready(&self) -> bool {
        lock(&self.model)
            .as_deref()
            .is_some_and(|id| self.entry(id).is_ok_and(|entry| self.verified(entry)))
    }

    pub fn clean(&self, raw: String, profile: String) -> Result<CleanupResult, MobileError> {
        let rule = rule_text(&raw)?;
        let profile = Profile::parse(&profile)
            .ok_or_else(|| MobileError::invalid("unknown cleanup profile"))?;
        let english = self.english_text(&raw, false);
        self.run(
            rule,
            &Tuned::built_in(profile),
            self.watch(),
            english,
            false,
        )
    }

    pub fn clean_with(
        &self,
        raw: String,
        options: CleanupOptions,
    ) -> Result<CleanupResult, MobileError> {
        let tuned = Tuned::built_in(options.profile()?);
        let _loaded = self.stay_loaded();
        let watch = self.watch();
        let english = options.english(&raw, Some(self));
        clean_pieces(&raw, &options, |piece| {
            self.run(
                piece.to_owned(),
                &tuned,
                watch,
                english,
                options.selected_text,
            )
        })
    }

    /// Whether the chosen model goes ahead of the system model for English with this style, so
    /// that Android takes the speech model out of memory for it too.
    pub fn goes_first(&self, options: CleanupOptions, prompt: String) -> Result<bool, MobileError> {
        let tuned = tuned(&options, prompt)?;
        Ok(lock(&self.model).as_deref() == Some(LLM_EDIT)
            && catalog::plain_correction(&tuned, "en"))
    }

    /// Whether the chosen model only reads English and `text` reads as another language,
    /// so that a selected text that was not cleaned can say why.
    pub fn other_language(&self, text: String) -> bool {
        let english_only = matches!(lock(&self.model).as_deref(), Some(LLM_EDIT | LLM_CLEANUP));
        english_only && !language::reads_as_english(&text)
    }

    /// Ends the cleanup that runs now, with the outcome `timeout`. It also ends one that still
    /// waits for memory or for its model.
    pub fn cancel(&self) {
        self.cancels.cancel();
    }

    /// The timings of the pieces since the last call, for the log of the app.
    pub fn timings(&self) -> Vec<CleanupTiming> {
        std::mem::take(&mut *lock(&self.timings))
    }

    pub fn unload(&self) {
        self.client.unload();
        self.wait_for_unload();
    }

    pub fn shutdown(&self) {
        self.client.shutdown();
    }
}

/// Keeps the model in memory between the pieces of one text. It is unloaded when the last one ends.
pub(crate) struct Loaded<'a>(&'a LocalCleanup);

impl Drop for Loaded<'_> {
    fn drop(&mut self) {
        let last = self.0.holders.fetch_sub(1, Ordering::AcqRel) == 1;
        if last && self.0.client.status().model.is_some() {
            self.0.unload();
        }
    }
}

impl LocalCleanup {
    fn wait_for_unload(&self) {
        self.client.wait_for(LOAD_TIMEOUT, |status| {
            status.model.is_none() && status.state != hushpen_engine::LlmState::Loading
        });
    }

    fn with_backend(
        data_dir: String,
        memory: u64,
        backend: impl Fn() -> Option<Arc<dyn Backend>> + Send + Sync + 'static,
    ) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        std::fs::create_dir_all(&data).map_err(MobileError::failed)?;
        let log = EngineLog::open_scoped(&data.join("logs/local-cleanup.log"), "llm")
            .map_err(MobileError::failed)?;
        let server = InProcess::new(move |input, output| {
            if let Some(backend) = backend() {
                let version = hushpen_core::BUILD_VERSION.into();
                hushpen_llm::server::serve(input, output, ServerConfig { version, backend });
            }
        });
        Ok(Arc::new(Self {
            data,
            memory,
            budget: AtomicU64::new(0),
            model: Mutex::new(None),
            english: AtomicBool::new(true),
            client: LlmClient::start_link(Link::InProcess(server), Timing::llm(), log),
            operation: Mutex::new(()),
            holders: AtomicUsize::new(0),
            cancels: Cancels::new(),
            timings: Mutex::new(Vec::new()),
            paces: Mutex::new(HashMap::new()),
        }))
    }

    pub(crate) fn stay_loaded(&self) -> Loaded<'_> {
        self.holders.fetch_add(1, Ordering::AcqRel);
        Loaded(self)
    }

    /// Another model can still be there for a moment after [`LocalCleanup::set_model`].
    fn in_memory(&self, entry: &catalog::ModelEntry) -> bool {
        let name = hushpen_llm::backend::model_name(&self.path(entry));
        self.client.status().model == Some(name)
    }

    fn has_memory(&self, id: &str) -> bool {
        let configured = self.budget.load(Ordering::Acquire);
        let budget = crate::memory::available().map_or(configured, |live| live.min(configured));
        catalog::phone_cleanup_memory(id).is_some_and(|needed| needed <= budget)
    }

    fn wait_for_memory(&self, id: &str, watch: Watch<'_>) -> bool {
        let found = watch.wait(Duration::from_millis(500), |_| {
            let found = self.has_memory(id);
            if !found {
                std::thread::sleep(Duration::from_millis(50));
            }
            found.then_some(())
        });
        found.is_some() || self.has_memory(id)
    }

    fn entry(&self, id: &str) -> Result<&'static catalog::ModelEntry, MobileError> {
        catalog::phone_models(self.memory)
            .into_iter()
            .find(|entry| entry.kind == ModelKind::Cleanup && entry.id == id)
            .ok_or_else(|| MobileError::invalid("cleanup model does not fit this device"))
    }

    fn path(&self, entry: &catalog::ModelEntry) -> PathBuf {
        self.data.join("models/llm").join(&entry.files[0].file)
    }

    fn verified(&self, entry: &catalog::ModelEntry) -> bool {
        let pin = &entry.files[0];
        let path = self.path(entry);
        hushpen_store::model_files::is_verified(&path)
            && hushpen_store::model_files::check(&path, pin.bytes, &pin.sha256)
                == hushpen_store::model_files::Check::Ready
    }

    pub(crate) fn rewrite(
        &self,
        text: String,
        instruction: String,
    ) -> Result<CleanupResult, MobileError> {
        self.work(text, None, self.watch(), |family, text| {
            family?.follows_instructions().then(|| LlmWork::Command {
                instruction,
                selection: text.to_owned(),
                max_tokens: edit_max_tokens(text),
            })
        })
    }

    /// Sees a [`LocalCleanup::cancel`] from now on. All pieces of a text share one.
    pub(crate) fn watch(&self) -> Watch<'_> {
        self.cancels.watch()
    }

    /// Whether the English-only editor may read `text`, which is the whole of what is cleaned: one
    /// block of it can be only names. Give it the words as they came, before the rules drop any:
    /// "er" and "um" are fillers in English and words elsewhere. Selected text was not dictated,
    /// so the dictation language says nothing about it.
    pub(crate) fn english_text(&self, text: &str, selected: bool) -> bool {
        (selected || self.english.load(Ordering::Acquire)) && language::reads_as_english(text)
    }

    pub(crate) fn prefers_editor(&self, tuned: &Tuned, english: bool) -> bool {
        let selected = lock(&self.model).as_deref() == Some(LLM_EDIT);
        selected && english && catalog::plain_correction(tuned, "en") && self.available()
    }

    /// `english` is [`LocalCleanup::english_text`] of the whole text that `rule` is a part of.
    /// `whole` is for selected text: it is cleaned whole or not at all, also when it takes several jobs.
    pub(crate) fn run(
        &self,
        rule: String,
        tuned: &Tuned,
        watch: Watch<'_>,
        english: bool,
        whole: bool,
    ) -> Result<CleanupResult, MobileError> {
        if rule.len() > 1024 * 1024 {
            return Err(MobileError::invalid("cleanup text exceeds 1 MiB"));
        }
        let job = |piece: &str| {
            let cleanup = Some((tuned, english));
            self.work(piece.to_owned(), cleanup, watch, |family, rule| {
                Some(LlmWork::Cleanup {
                    system: family
                        .map_or_else(String::new, |family| job_instructions(family, tuned)),
                    user: rule.to_owned(),
                    max_tokens: 512,
                    limit_reply: true,
                })
            })
        };
        let max = self
            .model_for(Some((tuned, english)))
            .map_or(PIECE_CHARS, |id| self.piece_chars(&id));
        if rule.chars().count() <= max {
            return job(&rule);
        }
        let _loaded = self.stay_loaded();
        in_pieces(&rule, max, whole, job)
    }

    /// The model of a job: the chosen one, or with Kirinki Edit the one that can clean a text as
    /// `cleanup` asks, with whether it is English. An edit has no `cleanup`. `None` when no model
    /// can do the job.
    fn model_for(&self, cleanup: Option<(&Tuned, bool)>) -> Option<String> {
        let id = lock(&self.model).clone()?;
        if id == LLM_CLEANUP {
            return cleanup?.1.then_some(id);
        }
        if id != LLM_EDIT {
            return Some(id);
        }
        let (tuned, english) = cleanup?;
        let language = if english { "en" } else { "" };
        catalog::correction_model(tuned, language, |candidate| {
            self.entry(candidate)
                .is_ok_and(|entry| self.verified(entry))
        })
        .map(str::to_owned)
    }

    fn pace(&self, id: &str) -> u64 {
        lock(&self.paces).get(id).copied().unwrap_or(FIRST_PACE)
    }

    /// How many characters of a dictation the model takes in one job on this phone.
    fn piece_chars(&self, id: &str) -> usize {
        // Kirinki Edit is small and cuts a long text on its own.
        if id == LLM_EDIT {
            return PIECE_CHARS;
        }
        let fits = PIECE_AIM.as_micros() / u128::from(self.pace(id).max(1));
        usize::try_from(fits)
            .unwrap_or(PIECE_CHARS)
            .clamp(PART_CHARS, PIECE_CHARS)
    }

    /// Twice the time that `characters` should take on this phone, within the limits.
    fn job_timeout(&self, id: &str, characters: u32) -> Duration {
        let twice = self.pace(id).saturating_mul(2 * u64::from(characters));
        Duration::from_micros(twice).clamp(JOB_TIMEOUT, SLOW_JOB_TIMEOUT)
    }

    /// Takes in how long a finished job took.
    fn learn(&self, id: &'static str, characters: u32, took: Duration) {
        if characters < PACE_CHARS {
            return;
        }
        let pace = u64::try_from(took.as_micros() / u128::from(characters)).unwrap_or(u64::MAX);
        lock(&self.paces)
            .entry(id)
            .and_modify(|known| *known = known.midpoint(pace))
            .or_insert(pace);
    }

    /// A job did not finish in `limit`, so the next one gets more time.
    fn learn_slow(&self, id: &'static str, characters: u32, limit: Duration) {
        let characters = u128::from(characters).max(PART_CHARS as u128);
        let pace = u64::try_from(limit.as_micros() / characters).unwrap_or(u64::MAX);
        let mut paces = lock(&self.paces);
        let known = paces.entry(id).or_insert(FIRST_PACE);
        *known = (*known).max(pace);
    }

    fn work(
        &self,
        rule: String,
        cleanup: Option<(&Tuned, bool)>,
        watch: Watch<'_>,
        job: impl FnOnce(Option<PromptFamily>, &str) -> Option<LlmWork>,
    ) -> Result<CleanupResult, MobileError> {
        // A cancelled cleanup can still hold the model for a moment.
        let operation = watch.wait(BUSY_TIMEOUT, |time| match self.operation.try_lock() {
            Ok(operation) => Some(operation),
            Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Err(TryLockError::WouldBlock) => {
                std::thread::sleep(time.min(Duration::from_millis(20)));
                None
            }
        });
        let Some(_operation) = operation else {
            return Ok(result(
                rule,
                if watch.cancelled() {
                    Outcome::Timeout
                } else {
                    Outcome::Unavailable
                },
            ));
        };
        let Some(id) = self.model_for(cleanup) else {
            return Ok(result(rule, Outcome::Unavailable));
        };
        let entry = self.entry(&id)?;
        // A model that stayed loaded has its memory already.
        let ready =
            self.verified(entry) && (self.in_memory(entry) || self.wait_for_memory(&id, watch));
        if watch.cancelled() {
            return Ok(result(rule, Outcome::Timeout));
        }
        if !ready {
            return Ok(result(rule, Outcome::Unavailable));
        }
        let family = PromptFamily::from_model_name(&entry.files[0].file);
        if family.is_none() && entry.id != LLM_EDIT {
            return Err(MobileError::failed("unknown cleanup model family"));
        }
        let Some(work) = job(family, &rule) else {
            return Ok(result(rule, Outcome::Unavailable));
        };
        let command = matches!(work, LlmWork::Command { .. });
        let threads = crate::threads::cleanup_threads();
        let mut timing = CleanupTiming {
            load_ms: 0,
            ms: 0,
            characters: u32::try_from(rule.chars().count()).unwrap_or(u32::MAX),
            read: 0,
            written: 0,
            threads: u32::try_from(threads).unwrap_or(u32::MAX),
            outcome: String::new(),
        };
        let began = Instant::now();
        let warm = self.in_memory(entry);
        let spec = LlmSpec {
            family: family.map(|family| family.as_str().into()),
            gpu: hushpen_engine::gpu_for_load(),
            threads,
            idle: Idle::KEEP,
            ..LlmSpec::new(self.path(entry))
        };
        let load = self.client.load_model(spec);
        let loaded = watch.wait(LOAD_TIMEOUT, |time| load.wait_timeout(time));
        if !warm {
            timing.load_ms = millis(began);
        }
        if watch.cancelled() || !matches!(loaded, Some(Ok(_))) {
            self.client.unload();
            // The load may still be queued, before the worker publishes Loading.
            if loaded.is_none() && watch.cancelled() {
                let _ = load.wait_timeout(LOAD_TIMEOUT);
            }
            self.wait_for_unload();
            let outcome = if loaded.is_none() || watch.cancelled() {
                Outcome::Timeout
            } else {
                Outcome::Error
            };
            self.note(timing, outcome.key());
            return Ok(result(rule, outcome));
        }
        let limit = if command {
            JOB_TIMEOUT
        } else {
            self.job_timeout(&entry.id, timing.characters)
        };
        let began = Instant::now();
        let job = self.client.run(work);
        let outcome = watch.wait(limit, |time| job.wait_timeout(time));
        timing.ms = millis(began);
        if let Some(LlmOutcome::Done(done)) = &outcome {
            timing.read = done.stats.new_tokens;
            timing.written = done.stats.gen_tokens;
        }
        match &outcome {
            Some(LlmOutcome::Done(_)) if !command => {
                self.learn(&entry.id, timing.characters, began.elapsed());
            }
            None if !command && !watch.cancelled() => {
                self.learn_slow(&entry.id, timing.characters, limit);
            }
            _ => {}
        }
        if outcome.is_none() {
            job.cancel();
            hushpen_core::pace::skip();
        }
        if self.holders.load(Ordering::Acquire) == 0 {
            self.unload();
        }
        let done = match outcome {
            Some(LlmOutcome::Done(done)) if command => edited(rule, &done.text),
            Some(LlmOutcome::Done(done)) => match guard::check(&rule, &done.text) {
                Ok(text) => result(text, Outcome::Used),
                Err(_) => result(rule, Outcome::GuardRejected),
            },
            Some(LlmOutcome::Failed(failure)) if command => {
                result(rule, Outcome::of_failure(&failure.code))
            }
            Some(LlmOutcome::Failed(failure)) => result(rule, piece_failure(&failure.code)),
            Some(LlmOutcome::Cancelled) => result(rule, Outcome::Unavailable),
            None => result(rule, Outcome::Timeout),
        };
        self.note(timing, &done.outcome);
        Ok(done)
    }

    fn note(&self, timing: CleanupTiming, outcome: &str) {
        let mut timings = lock(&self.timings);
        if timings.len() == TIMINGS {
            timings.remove(0);
        }
        timings.push(CleanupTiming {
            outcome: outcome.into(),
            ..timing
        });
    }
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// How a cleanup of one piece failed. Text that repeats itself can make a small model repeat it
/// until its answer is too long. That is the fault of this piece: the model is fine for the next.
pub(crate) fn piece_failure(code: &str) -> Outcome {
    match code {
        LLM_PROMPT_TOO_LONG => Outcome::GuardRejected,
        _ => Outcome::of_failure(code),
    }
}

fn job_instructions(family: PromptFamily, tuned: &Tuned) -> String {
    cleanup_prompt(Target::Local(family), tuned, &[]).job_system()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::llm_protocol::JobStats;
    use hushpen_llm::backend::{
        CancelFlag, JobError, JobOutput, JobSpec, LoadError, LoadInfo, LoadSpec, Session,
        SessionBody, SessionEnd,
    };
    use hushpen_store::model_files::write_stamp;

    /// Gives each text back in capital letters. A text with "again" is too long for it.
    struct Fake {
        load: Duration,
        jobs: Arc<AtomicUsize>,
    }

    struct FakeSession(Arc<AtomicUsize>);

    impl Session for FakeSession {
        fn run(&mut self, job: &JobSpec, _: &CancelFlag) -> Result<JobOutput, JobError> {
            self.0.fetch_add(1, Ordering::AcqRel);
            if job.user.contains("again") {
                return Err(JobError::failed(
                    LLM_PROMPT_TOO_LONG,
                    "the answer is too long",
                ));
            }
            Ok(JobOutput {
                text: job.user.to_uppercase(),
                stats: JobStats::default(),
            })
        }
    }

    impl Backend for Fake {
        fn backend_name(&self) -> &'static str {
            "cpu"
        }

        fn with_session(
            &self,
            _: &LoadSpec,
            body: &mut SessionBody<'_>,
        ) -> Result<SessionEnd, LoadError> {
            std::thread::sleep(self.load);
            let mut session = FakeSession(Arc::clone(&self.jobs));
            Ok(body(&mut session, LoadInfo { ms: 1, gpu: false }))
        }
    }

    /// A phone with S1-mini whose weights are empty, and the count of the jobs that its model got.
    fn phone(load: Duration) -> (tempfile::TempDir, Arc<LocalCleanup>, Arc<AtomicUsize>) {
        slow_phone(Duration::ZERO, load)
    }

    /// The worker needs `start` until it takes its first load.
    fn slow_phone(
        start: Duration,
        load: Duration,
    ) -> (tempfile::TempDir, Arc<LocalCleanup>, Arc<AtomicUsize>) {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&jobs);
        let data = folder.path().to_string_lossy().into_owned();
        let local = LocalCleanup::with_backend(data, 16_000_000_000, move || {
            let jobs = Arc::clone(&seen);
            std::thread::sleep(start);
            Some(Arc::new(Fake { load, jobs }) as Arc<dyn Backend>)
        })
        .unwrap();
        let entry = local.entry("s1-mini").unwrap();
        let path = local.path(entry);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let weights = std::fs::File::create(&path).unwrap();
        weights.set_len(entry.files[0].bytes).unwrap();
        drop(weights);
        write_stamp(&path, &entry.files[0].sha256).unwrap();
        local.set_model("s1-mini".into()).unwrap();
        local.set_memory_budget(u64::MAX);
        (folder, local, jobs)
    }

    fn options() -> CleanupOptions {
        CleanupOptions {
            rules: true,
            spoken_punctuation: false,
            profile: "general".into(),
            selected_text: false,
            language: String::new(),
        }
    }

    /// Cancels a cleanup after 200 ms and gives its outcome and how long it took after that.
    fn cancelled(local: &Arc<LocalCleanup>) -> (String, Duration) {
        let running = Arc::clone(local);
        let job = std::thread::spawn(move || running.clean_with("hello there".into(), options()));
        std::thread::sleep(Duration::from_millis(200));
        let asked = Instant::now();
        local.cancel();
        let outcome = job.join().unwrap().unwrap().outcome;
        (outcome, asked.elapsed())
    }

    #[test]
    fn cancelling_an_active_load_waits_for_unload() {
        let (_folder, local, jobs) = phone(Duration::from_millis(600));
        let running = Arc::clone(&local);
        let job = std::thread::spawn(move || running.clean_with("hello there".into(), options()));
        assert!(local.client.wait_for(Duration::from_secs(3), |s| s.state
            == hushpen_engine::LlmState::Loading));
        local.cancel();
        assert_eq!(job.join().unwrap().unwrap().outcome, "timeout");
        let status = local.client.status();
        assert_ne!(status.state, hushpen_engine::LlmState::Loading);
        assert!(status.model.is_none());
        assert_eq!(jobs.load(Ordering::Acquire), 0);
        local.shutdown();
    }

    #[test]
    fn a_cancel_ends_the_wait_for_memory_but_drains_an_active_load() {
        let (_folder, local, jobs) = phone(Duration::from_secs(4));
        local.set_memory_budget(0);
        let (outcome, took) = cancelled(&local);
        assert_eq!(outcome, "timeout", "not \"unavailable\", as without memory");
        assert!(took < Duration::from_secs(2), "{took:?}");

        local.set_memory_budget(u64::MAX);
        let (outcome, took) = cancelled(&local);
        assert_eq!(outcome, "timeout");
        assert!(took >= Duration::from_secs(3), "{took:?}");
        assert!(local.client.status().model.is_none());
        assert_eq!(jobs.load(Ordering::Acquire), 0);
        assert!(
            local.client.wait_for(Duration::from_secs(6), |status| {
                status.model.is_none() && status.state.as_str() == "ready"
            }),
            "worker stayed {} after cancellation",
            local.client.status().state.as_str()
        );
        local.shutdown();
    }

    #[test]
    fn a_cancel_before_the_worker_is_ready_leaves_no_model_in_memory() {
        let (_folder, local, jobs) = slow_phone(Duration::from_secs(1), Duration::ZERO);
        let (outcome, took) = cancelled(&local);
        assert_eq!(outcome, "timeout");
        assert!(took < Duration::from_millis(700), "{took:?}");
        let loaded = local
            .client
            .wait_for(Duration::from_secs(2), |status| status.model.is_some());
        assert!(!loaded, "nobody would unload it");
        let next = local.clean_with("hello there".into(), options()).unwrap();
        assert_eq!(next.outcome, "used");
        assert_eq!(jobs.load(Ordering::Acquire), 1);
        local.shutdown();
    }

    #[test]
    fn a_cleanup_waits_for_the_one_that_was_just_cancelled() {
        let (_folder, local, _) = phone(Duration::ZERO);
        let running = lock(&local.operation);
        let waiting = Arc::clone(&local);
        let next = std::thread::spawn(move || waiting.clean_with("hello there".into(), options()));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!next.is_finished());
        drop(running);
        assert_eq!(next.join().unwrap().unwrap().outcome, "used");
        local.shutdown();
    }

    #[test]
    fn a_long_selected_line_is_cleaned_whole_or_not_at_all() {
        let (_folder, local, jobs) = phone(Duration::ZERO);
        // One line, longer than a first job takes. The model refuses only its second piece.
        let text = "We meet at ten. ".repeat(20) + "Then we meet again.";
        let selected = CleanupOptions {
            selected_text: true,
            ..options()
        };
        let done = local.clean_with(text.clone(), selected).unwrap();
        assert_eq!(jobs.load(Ordering::Acquire), 2);
        assert_eq!((done.text, done.outcome.as_str()), (text, "guard_rejected"));
        local.shutdown();
    }

    #[test]
    fn a_long_dictation_gets_short_pieces_until_the_phone_shows_it_is_fast() {
        let (_folder, local, _) = phone(Duration::ZERO);
        let text = "We meet at ten. ".repeat(90);
        let lengths = |local: &LocalCleanup| -> Vec<u32> {
            let done = local.clean_with(text.clone(), options()).unwrap();
            assert_eq!(
                (done.text, done.outcome.as_str()),
                (text.trim().to_uppercase(), "used")
            );
            local.timings().iter().map(|one| one.characters).collect()
        };
        let first = lengths(&local);
        assert!(
            first.len() >= 5 && first.iter().all(|&size| size <= 300),
            "{first:?}"
        );
        // The model answered at once, so the next dictation goes in one piece.
        assert_eq!(lengths(&local).len(), 1);
        local.shutdown();
    }

    #[test]
    fn a_slow_phone_gets_more_time_for_the_next_piece() {
        let (_folder, local, _) = phone(Duration::ZERO);
        assert_eq!(local.piece_chars("s1-mini"), 300);
        assert_eq!(local.job_timeout("s1-mini", 300), JOB_TIMEOUT);
        local.learn_slow("s1-mini", 300, JOB_TIMEOUT);
        assert_eq!(local.piece_chars("s1-mini"), 300);
        assert_eq!(local.job_timeout("s1-mini", 300), Duration::from_secs(60));
        assert_eq!(local.job_timeout("s1-mini", 1500), SLOW_JOB_TIMEOUT);
        // 1500 characters in 3 s: a fast phone takes long pieces again, within the usual time.
        for _ in 0..8 {
            local.learn("s1-mini", 1500, Duration::from_secs(3));
        }
        assert_eq!(local.piece_chars("s1-mini"), 1500);
        assert_eq!(local.job_timeout("s1-mini", 1500), JOB_TIMEOUT);
        // Kirinki Edit cuts a long text on its own.
        assert_eq!(local.piece_chars(LLM_EDIT), 1500);
        local.shutdown();
    }

    #[test]
    fn a_cancel_between_two_pieces_ends_the_text_but_not_the_next_one() {
        let (_folder, local, jobs) = phone(Duration::ZERO);
        // A fast phone, which takes the long pieces as they are.
        local.learn("s1-mini", 1500, Duration::from_secs(3));
        let tuned = Tuned::built_in(Profile::General);
        let text = "We meet at ten. ".repeat(300);
        let watch = local.watch();
        let done = clean_pieces(&text, &options(), |piece| {
            let done = local.run(piece.to_owned(), &tuned, watch, true, false);
            local.cancel();
            done
        })
        .unwrap();
        assert_eq!(jobs.load(Ordering::Acquire), 1);
        assert!(done.text.starts_with("WE MEET AT TEN.") && done.text.ends_with("We meet at ten."));
        let next = local.clean_with("hello there".into(), options()).unwrap();
        assert_eq!(next.outcome, "used");
        local.shutdown();
    }

    #[test]
    fn timings_say_how_long_each_piece_took_and_are_given_once() {
        let (_folder, local, _) = phone(Duration::from_millis(80));
        let loaded = local.stay_loaded();
        local.clean_with("hello there".into(), options()).unwrap();
        local
            .clean_with("again and again".into(), options())
            .unwrap();
        let timings = local.timings();
        let outcomes: Vec<&str> = timings.iter().map(|one| one.outcome.as_str()).collect();
        assert_eq!(outcomes, ["used", "guard_rejected"]);
        assert!(timings[0].load_ms >= 80 && timings[1].load_ms == 0);
        assert_eq!(timings[0].characters, 12, "the rules add a period");
        assert!(timings[0].threads > 0);
        assert!(local.timings().is_empty());
        drop(loaded);
        local.shutdown();
    }

    #[test]
    fn a_loaded_model_counts_only_for_its_own_cleanup() {
        let (_folder, local, _) = phone(Duration::ZERO);
        let _loaded = local.stay_loaded();
        local.clean_with("hello there".into(), options()).unwrap();
        assert!(local.in_memory(local.entry("s1-mini").unwrap()));
        let other = catalog::embedded().llm("qwen3.5-2b").unwrap();
        assert!(!local.in_memory(other));
        local.shutdown();
    }

    #[test]
    fn an_answer_that_never_ends_costs_only_its_own_piece() {
        let (_folder, local, jobs) = phone(Duration::ZERO);
        let alone = local
            .clean_with("again and again".into(), options())
            .unwrap();
        assert_eq!(alone.outcome, "guard_rejected");
        let text = format!(
            "{}{}",
            "Now again. ".repeat(130),
            "We meet at ten. ".repeat(60)
        );
        let done = local.clean_with(text, options()).unwrap();
        assert_eq!(done.outcome, "used");
        assert!(done.text.ends_with("WE MEET AT TEN."), "{}", done.text);
        assert!(jobs.load(Ordering::Acquire) > 2);
        local.shutdown();
    }

    #[test]
    fn local_profiles_use_desktop_prompts() {
        assert_eq!(
            job_instructions(PromptFamily::S1Mini, &Tuned::built_in(Profile::Email)),
            "[Styling: semi-formal] [Structure: prose] [Context: email]"
        );
        assert_eq!(
            job_instructions(PromptFamily::Qwen35, &Tuned::built_in(Profile::Notes)),
            Profile::Notes.prompt()
        );
        let custom = Tuned {
            prompt: "Write like a pirate.".into(),
            ..Tuned::built_in(Profile::Notes)
        };
        assert_eq!(
            job_instructions(PromptFamily::Qwen35, &custom),
            "Write like a pirate."
        );
        assert_eq!(
            job_instructions(PromptFamily::S1Mini, &custom),
            "[Styling: semi-formal] [Structure: lists] [Context: general]"
        );
    }

    /// [`phone`] with Kirinki Edit installed too, and chosen.
    fn kirinki_phone() -> (tempfile::TempDir, Arc<LocalCleanup>, Arc<AtomicUsize>) {
        let (folder, local, jobs) = phone(Duration::ZERO);
        let entry = local.entry(LLM_EDIT).unwrap();
        let path = local.path(entry);
        let weights = std::fs::File::create(&path).unwrap();
        weights.set_len(entry.files[0].bytes).unwrap();
        drop(weights);
        write_stamp(&path, &entry.files[0].sha256).unwrap();
        local.set_model(LLM_EDIT.into()).unwrap();
        (folder, local, jobs)
    }

    #[test]
    fn language_belongs_to_one_recording_and_never_to_a_selection() {
        let mut request = options();
        request.language = "de".into();
        assert!(!request.english("Sounds good.", None));
        request.selected_text = true;
        assert!(request.english("Sounds good.", None));
        request.language = "en".into();
        assert!(!request.english("Er will so was.", None));
        request.selected_text = false;
        assert!(request.english("Let me in.", None));
    }

    #[test]
    fn direct_s1_mini_checks_dictation_and_selection_before_running() {
        let (_folder, local, jobs) = phone(Duration::ZERO);
        let german = "Er will so was.";
        assert!(local.other_language(german.into()));
        for selected_text in [true, false] {
            let options = CleanupOptions {
                selected_text,
                ..options()
            };
            let done = local.clean_with(german.into(), options).unwrap();
            assert_ne!(done.outcome, "used");
        }
        local.set_english(false);
        assert_eq!(
            local
                .clean_with("Sounds good.".into(), options())
                .unwrap()
                .outcome,
            "unavailable"
        );
        assert_eq!(jobs.load(Ordering::Acquire), 0);
        let text = "Please send me teh report before noon.";
        assert!(!local.other_language(text.into()));
        let selected = CleanupOptions {
            selected_text: true,
            ..options()
        };
        assert_eq!(
            local.clean_with(text.into(), selected).unwrap().outcome,
            "used"
        );
        assert_eq!(jobs.load(Ordering::Acquire), 1);
    }

    #[test]
    fn kirinki_reads_the_language_from_the_words() {
        let (_folder, local, _) = kirinki_phone();
        let general = Tuned::built_in(Profile::General);
        let prefers = |text: &str| local.prefers_editor(&general, local.english_text(text, false));
        for text in ["ich komme morgen nach hause", "hola como estas nos vemos"] {
            assert!(!prefers(text), "{text}");
            assert!(local.other_language(text.into()), "{text}");
        }
        for text in ["We meet at the café.", "Send me your résumé."] {
            assert!(prefers(text), "{text}");
            assert!(!local.other_language(text.into()), "{text}");
        }
        // Another style goes to S1-mini, accents and all.
        let email = local.clean("we meet at the café".into(), "email".into());
        assert_eq!(email.unwrap().outcome, Outcome::Used.key());
        // The whole selected text says the language, not each block of it. It was not dictated, so
        // the dictation language says nothing about it.
        local.set_english(false);
        let selected = CleanupOptions {
            selected_text: true,
            ..options()
        };
        let text = "please send the report today\n\nPriya Raman, Bengaluru, Karnataka, India";
        let done = local.clean_with(text.into(), selected).unwrap();
        assert_eq!(done.outcome, Outcome::Used.key());
    }

    #[test]
    fn kirinki_goes_ahead_of_the_system_model_only_for_plain_english() {
        struct System;
        impl crate::SystemLlm for System {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, _: String) -> Result<String, MobileError> {
                Ok(format!("{text}!"))
            }
        }
        let (_folder, local, _) = kirinki_phone();
        let system = crate::SystemCleanup::new(Arc::new(System));
        system.set_local(Some(Arc::clone(&local)));
        let clean = |profile: &str| {
            let options = CleanupOptions {
                profile: profile.into(),
                ..options()
            };
            let first = local.goes_first(options.clone(), String::new()).unwrap();
            let done = system.clean_with("we meet at ten".into(), options);
            (first, done.unwrap().text)
        };
        assert_eq!(clean("general"), (true, "WE MEET AT TEN.".into()));
        assert_eq!(clean("email"), (false, "We meet at ten.!".into()));
        // A prompt the person wrote goes to a model that reads it.
        assert!(
            !local
                .goes_first(options(), "Write like a pirate.".into())
                .unwrap()
        );
        local.set_model("s1-mini".into()).unwrap();
        assert!(!local.goes_first(options(), String::new()).unwrap());
    }

    #[test]
    fn dictation_reads_the_language_before_the_rules_drop_words() {
        struct System;
        impl crate::SystemLlm for System {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, _: String) -> Result<String, MobileError> {
                Ok(format!("{text}!"))
            }
        }
        let (_folder, local, _) = kirinki_phone();
        let system = crate::SystemCleanup::new(Arc::new(System));
        system.set_local(Some(Arc::clone(&local)));
        // "er" and "um" are fillers in English and words in German and Portuguese, and "like" was
        // the only English word of the last one.
        for raw in ["er ist am see", "um cachorro late", "like, buenos dias"] {
            let alone = local.clean_with(raw.into(), options()).unwrap();
            assert_eq!(alone.outcome, "unavailable", "{raw}");
        }
        let beside = system.clean_with("er ist am see".into(), options());
        assert_eq!(beside.unwrap().text, "Ist am see.!");
        // Ambiguous raw input becomes unmistakably English after dropping "er".
        // Both paths would run the local model if they tested the rule text.
        let raw = "er sounds good";
        let ruled = options().rule_text(raw).unwrap();
        assert!(!language::reads_as_english(raw));
        assert!(language::reads_as_english(&ruled), "{ruled}");
        assert_eq!(
            local.clean_with(raw.into(), options()).unwrap().outcome,
            "unavailable"
        );
        assert_eq!(
            system.clean_with(raw.into(), options()).unwrap().text,
            format!("{ruled}!")
        );
        // A filler changes nothing for English.
        let said = local.clean_with("um, we should meet".into(), options());
        assert_eq!(said.unwrap().outcome, "used");
    }

    #[test]
    fn kirinki_takes_only_plain_english() {
        let (_folder, local, jobs) = kirinki_phone();
        // Even with S1-mini installed, another language must skip both English models.
        let general = Tuned::built_in(Profile::General);
        let prefers = |text: &str| local.prefers_editor(&general, local.english_text(text, false));
        assert!(prefers("hello there"));
        assert!(!prefers("नमस्ते"));
        let clean =
            |text: &str, profile: &str| local.clean(text.into(), profile.into()).unwrap().outcome;
        assert_eq!(clean("hello there", "general"), Outcome::Used.key());
        assert_eq!(
            clean("\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}", "general"),
            Outcome::Unavailable.key()
        );
        local.set_english(false);
        assert!(!prefers("hello there"));
        assert_eq!(clean("hello there", "general"), Outcome::Unavailable.key());
        assert_eq!(jobs.load(Ordering::Acquire), 1);
    }

    #[test]
    fn cleanup_rejects_unsafe_models_and_keeps_rule_text_without_verified_weights() {
        let folder = tempfile::tempdir().unwrap();
        let local =
            LocalCleanup::new(folder.path().to_string_lossy().into(), 6_000_000_000).unwrap();
        assert!(local.set_model("../../outside".into()).is_err());
        assert!(local.set_model("qwen3.5-2b".into()).is_err());
        local.set_model("s1-mini".into()).unwrap();
        assert!(!local.has_memory("s1-mini"));
        let needed = catalog::phone_cleanup_memory("s1-mini").unwrap();
        local.set_memory_budget(needed - 1);
        assert!(!local.has_memory("s1-mini"));
        let released = Arc::clone(&local);
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            released.set_memory_budget(needed);
        });
        assert!(local.wait_for_memory("s1-mini", local.watch()));
        release.join().unwrap();
        assert!(local.has_memory("s1-mini"));
        assert!(!local.ready());
        assert!(!local.available());
        let output = local
            .clean("um hello there".into(), "general".into())
            .unwrap();
        assert_eq!(
            (output.text.as_str(), output.outcome.as_str()),
            ("Hello there.", "unavailable")
        );
        assert!(local.clean("hello".into(), "unknown".into()).is_err());
        let output = local
            .clean_with(
                "um hello comma there".into(),
                CleanupOptions {
                    rules: true,
                    spoken_punctuation: false,
                    profile: "email".into(),
                    selected_text: false,
                    language: String::new(),
                },
            )
            .unwrap();
        assert_eq!(
            (output.text.as_str(), output.outcome.as_str()),
            ("Hello comma there.", "unavailable")
        );
        local.shutdown();
        assert!(LocalCleanup::new("relative".into(), 6_000_000_000).is_err());
    }
}
