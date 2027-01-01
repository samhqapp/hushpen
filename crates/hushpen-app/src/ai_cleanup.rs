//! The AI step of a dictation: gets the cleanup model ready, runs one job with a timeout that
//! counts only the generation, and checks the answer. Every way it can go wrong ends in the rule
//! text, never in an error for the user.

pub mod eager;
mod endpoint;

pub use endpoint::EndpointCleaner;

use crate::controller::CancelToken;
use crate::llm_host::LlmHost;
use crate::net::endpoint::Transport;
use crate::storage::Storage;
use hushpen_core::catalog::{LLM_EDIT, LLM_GENERAL, correction_model, llm_file};
use hushpen_core::cleanup::guard;
use hushpen_core::cleanup::outcome::Outcome;
use hushpen_core::cleanup::pieces::pieces;
use hushpen_core::error::{LLM_GUARD_REJECTED, LLM_UNAVAILABLE};
use hushpen_core::llm_prompt::{
    Profile, PromptFamily, Target, Tuned, cleanup_prompt, finish_cleanup,
};
use hushpen_core::online::Service;
use hushpen_core::remote::ONLINE;
use hushpen_engine::{LlmClient, LlmLoaded, LlmOutcome, LlmSpec, LlmState, LlmWork};
use hushpen_store::model_files;
use serde_json::{Map, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// The profile the cleanup uses, by key.
pub const PROFILE_SETTING: &str = "cleanup.profile";
/// The user's changes to the profiles: `<profile>.<field>` to the new value.
pub const PROFILE_EDITS_SETTING: &str = "cleanup.profileEdits";
const LAST_CUSTOM_ID_FIELD: &str = "lastCustomId";

const MIN_TOKENS: usize = 32;
const MAX_TOKENS: usize = 1024;

/// Where a running AI step stands, for the screens and the hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The model is loading.
    Preparing,
    /// The model is writing the cleaned text.
    Cleaning,
}

impl Phase {
    pub fn key(self) -> &'static str {
        match self {
            Phase::Preparing => "preparing",
            Phase::Cleaning => "cleaning",
        }
    }
}

/// The phase of the running step, shared with the thread that runs it.
#[derive(Default)]
pub struct Progress {
    phase: AtomicU8,
    piece: std::sync::Mutex<Option<(usize, usize, Instant)>>,
}

impl Progress {
    pub(crate) fn piece(&self, index: usize, count: usize) {
        *self.piece.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((index, count, Instant::now()));
    }

    pub(crate) fn fraction(&self) -> f32 {
        let Some((index, count, start)) = *self.piece.lock().unwrap_or_else(|p| p.into_inner())
        else {
            return 0.0;
        };
        let seconds = start.elapsed().as_secs_f32();
        (index as f32 + 0.94 * seconds / (seconds + 1.0)) / count as f32
    }

    pub fn set(&self, phase: Option<Phase>) {
        let value = match phase {
            None => 0,
            Some(Phase::Preparing) => 1,
            Some(Phase::Cleaning) => 2,
        };
        self.phase.store(value, Ordering::SeqCst);
    }

    pub fn get(&self) -> Option<Phase> {
        match self.phase.load(Ordering::SeqCst) {
            1 => Some(Phase::Preparing),
            2 => Some(Phase::Cleaning),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    Done(String),
    Remote {
        text: String,
        compute_ms: u64,
        wall_ms: u64,
    },
    TimedOut,
    Cancelled,
    /// The error code of the failure.
    Failed(String),
}

/// What runs the model. The real one is [`HostCleaner`]; tests pass a fake.
pub trait Cleaner: Send + Sync {
    /// Auto resolves the destination once, before any pieces go to a worker.
    fn set_profile(&mut self, _profile: Tuned) {}

    /// The language of the text, or an empty string when nothing says which.
    fn set_language(&mut self, _language: &str) {}

    /// Whether the text may be cleaned in parts while the user talks.
    fn eager(&self) -> bool {
        true
    }

    fn notice(&self) -> Option<String> {
        None
    }
    /// Gets the model into memory and returns the code of the failure when it cannot.
    fn prepare(&self, token: &CancelToken, progress: &Progress) -> Result<(), String>;

    /// Cleans `text`. `keep` are dictionary words in it that the model must not change. The
    /// `timeout` counts from the moment the job is sent.
    fn clean(&self, text: &str, keep: &[String], timeout: Duration, token: &CancelToken)
    -> Attempt;

    /// Command Mode: edits `selection` as the spoken `instruction` says.
    fn edit(
        &self,
        instruction: &str,
        selection: &str,
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt;
}

/// How one AI step ended: the outcome, the text to use, and what the history row keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub outcome: Outcome,
    /// The error code behind the outcome, or `OK`.
    pub code: String,
    /// The model's text, only when it was used.
    pub text: Option<String>,
    pub ms: u64,
    pub timing: Timing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timing {
    pub compute_ms: Option<u64>,
    pub network_ms: Option<u64>,
}

impl Timing {
    pub(crate) fn add(&mut self, other: Self) {
        if let Some(ms) = other.compute_ms {
            self.compute_ms = Some(self.compute_ms.unwrap_or_default().saturating_add(ms));
        }
        if let Some(ms) = other.network_ms {
            self.network_ms = Some(self.network_ms.unwrap_or_default().saturating_add(ms));
        }
    }
}

impl Record {
    pub fn off() -> Self {
        Self {
            outcome: Outcome::Off,
            code: Outcome::Off.code(None),
            text: None,
            ms: 0,
            timing: Timing::default(),
        }
    }

    fn failed(outcome: Outcome, failure: Option<&str>, began: Instant) -> Self {
        Self {
            outcome,
            code: outcome.code(failure),
            text: None,
            ms: elapsed_ms(began),
            timing: Timing::default(),
        }
    }
}

/// Runs the AI step for `rule`, the text the rules produced. `keep` are the dictionary words
/// that the rule text has: an answer that drops one is rejected. A `None` result means the user
/// cancelled and nothing should be inserted.
///
/// A long text is cleaned in pieces of at most [`PIECE_CHARS`], cut at sentence ends: a 10
/// minute dictation does not fit S1-mini's 2048-token context with its answer. A piece the
/// model fails keeps its rule text; after a timeout or a worker failure the rest keeps it too.
pub fn run(
    cleaner: Option<&dyn Cleaner>,
    rule: &str,
    keep: &[String],
    timeout: Duration,
    token: &CancelToken,
    progress: &Progress,
) -> Option<Record> {
    let parts = pieces(rule, PIECE_CHARS);
    if parts.len() < 2 {
        return run_piece(cleaner, rule, keep, timeout, token, progress);
    }
    let began = Instant::now();
    let mut text = String::new();
    let mut used = 0;
    let mut first_failure: Option<Record> = None;
    let mut stopped = false;
    let mut timing = Timing::default();
    let count = parts.len();
    for (index, (piece, gap)) in parts.into_iter().enumerate() {
        let mut piece_text = piece.to_owned();
        if !stopped {
            progress.piece(index, count);
            let piece_keep = hushpen_core::dictionary::keep_in(piece, keep);
            let record = run_piece(cleaner, piece, &piece_keep, timeout, token, progress)?;
            timing.add(record.timing);
            match record.text {
                Some(cleaned) => {
                    used += 1;
                    piece_text = cleaned;
                }
                None => {
                    stopped = record.outcome != Outcome::GuardRejected;
                    first_failure.get_or_insert(record);
                }
            }
        }
        text.push_str(&piece_text);
        text.push_str(gap);
    }
    Some(match first_failure {
        Some(record) if used == 0 => Record {
            timing,
            ms: elapsed_ms(began),
            ..record
        },
        _ => Record {
            outcome: Outcome::Used,
            code: Outcome::Used.code(None),
            text: Some(text.trim_end().to_owned()),
            timing,
            ms: elapsed_ms(began),
        },
    })
}

/// The longest piece of text one cleanup job gets: about 250 words, near 350 tokens, so the
/// prompt and an answer of the same size fit a 2048-token context with room to spare.
pub const PIECE_CHARS: usize = 1500;

fn run_piece(
    cleaner: Option<&dyn Cleaner>,
    rule: &str,
    keep: &[String],
    timeout: Duration,
    token: &CancelToken,
    progress: &Progress,
) -> Option<Record> {
    step(
        cleaner,
        token,
        progress,
        |cleaner| cleaner.clean(rule, keep, timeout, token),
        |text| guard::check_keeping(rule, text, keep),
    )
}

/// Runs the model on a selection for Command Mode. The answer is checked against the selection,
/// and every outcome but `Used` means the selection stays as it is.
pub fn run_edit(
    cleaner: Option<&dyn Cleaner>,
    instruction: &str,
    selection: &str,
    timeout: Duration,
    token: &CancelToken,
    progress: &Progress,
) -> Option<Record> {
    step(
        cleaner,
        token,
        progress,
        |cleaner| cleaner.edit(instruction, selection, timeout, token),
        |text| guard::check_command(selection, text),
    )
}

fn step(
    cleaner: Option<&dyn Cleaner>,
    token: &CancelToken,
    progress: &Progress,
    job: impl FnOnce(&dyn Cleaner) -> Attempt,
    check: impl FnOnce(&str) -> Result<String, guard::Rejection>,
) -> Option<Record> {
    let began = Instant::now();
    let Some(cleaner) = cleaner else {
        return Some(Record::failed(
            Outcome::Unavailable,
            Some(LLM_UNAVAILABLE),
            began,
        ));
    };
    progress.set(Some(Phase::Preparing));
    let prepared = cleaner.prepare(token, progress);
    if token.is_cancelled() {
        progress.set(None);
        return None;
    }
    if let Err(code) = prepared {
        progress.set(None);
        return Some(Record::failed(
            Outcome::of_failure(&code),
            Some(&code),
            began,
        ));
    }
    progress.set(Some(Phase::Cleaning));
    // The clock of the job starts here: the load above is not part of it.
    let began = Instant::now();
    let attempt = job(cleaner);
    progress.set(None);
    match attempt {
        Attempt::Cancelled => None,
        Attempt::TimedOut => Some(Record::failed(Outcome::Timeout, None, began)),
        Attempt::Failed(code) => Some(Record::failed(
            Outcome::of_failure(&code),
            Some(&code),
            began,
        )),
        Attempt::Done(text) => Some(checked(text, elapsed_ms(began), None, check)),
        Attempt::Remote {
            text,
            compute_ms,
            wall_ms,
        } => Some(checked(text, compute_ms, Some(wall_ms), check)),
    }
}

fn checked(
    text: String,
    compute_ms: u64,
    remote_wall: Option<u64>,
    check: impl FnOnce(&str) -> Result<String, guard::Rejection>,
) -> Record {
    let text = check(&text).ok();
    let outcome = if text.is_some() {
        Outcome::Used
    } else {
        Outcome::GuardRejected
    };
    Record {
        outcome,
        code: outcome.code(text.is_none().then_some(LLM_GUARD_REJECTED)),
        text,
        ms: remote_wall.unwrap_or(compute_ms),
        timing: Timing {
            compute_ms: Some(compute_ms),
            network_ms: remote_wall.map(|wall| wall.saturating_sub(compute_ms)),
        },
    }
}

fn elapsed_ms(began: Instant) -> u64 {
    u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// How many tokens a cleaned text may take: the guard's length limit, at about 2 characters a
/// token so that a language with long words is not cut short.
fn max_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    let tokens = (chars * 3 / 2 + 40) / 2;
    u32::try_from(tokens.clamp(MIN_TOKENS, MAX_TOKENS)).unwrap_or(MAX_TOKENS as u32)
}

/// How many tokens an edit of `selection` may take: the edit can be longer than the text, so
/// the limit is twice that of a cleanup, up to the same ceiling.
fn edit_max_tokens(selection: &str) -> u32 {
    max_tokens(selection)
        .saturating_mul(2)
        .min(MAX_TOKENS as u32)
}

fn stored_profile(storage: &Storage) -> Profile {
    storage
        .settings
        .get(PROFILE_SETTING)
        .and_then(|value| value.as_str().and_then(Profile::parse))
        .unwrap_or(Profile::General)
}

pub fn selected_profile(storage: &Storage) -> Profile {
    let profile = stored_profile(storage);
    if matches!(profile, Profile::Custom(_)) {
        return existing_profile(&profile_edits(storage), profile);
    }
    profile
}

/// The chosen profile with the user's changes.
pub fn profile(storage: &Storage) -> Tuned {
    profile_of(storage, stored_profile(storage))
}

/// `profile` with the user's changes.
pub fn profile_of(storage: &Storage, profile: Profile) -> Tuned {
    let edits = profile_edits(storage);
    profile_with(&edits, existing_profile(&edits, profile))
}

pub fn profile_label(storage: &Storage, profile: Profile) -> String {
    if matches!(profile, Profile::Custom(_)) {
        return label_with(&profile_edits(storage), profile);
    }
    profile.label().to_owned()
}

pub fn profiles(storage: &Storage) -> impl Iterator<Item = Tuned> + use<> {
    profiles_with_labels(storage).map(|(tuned, _)| tuned)
}

/// Take one settings snapshot for the whole list of previews and their labels.
pub fn profiles_with_labels(storage: &Storage) -> impl Iterator<Item = (Tuned, String)> + use<> {
    let edits = profile_edits(storage);
    let mut custom: Vec<_> = custom_profiles(&edits).map(|(id, _)| id).collect();
    custom.sort_unstable();
    Profile::ALL
        .into_iter()
        .chain(custom.into_iter().map(Profile::Custom))
        .map(move |profile| (profile_with(&edits, profile), label_with(&edits, profile)))
}

fn label_with(edits: &Map<String, Value>, profile: Profile) -> String {
    match profile {
        Profile::Custom(_) => custom_name(edits, profile).unwrap_or(Profile::General.label()),
        _ => profile.label(),
    }
    .to_owned()
}

fn profile_with(edits: &Map<String, Value>, profile: Profile) -> Tuned {
    Tuned::from_edits(profile, |key| {
        edits.get(key).and_then(Value::as_str).map(str::to_owned)
    })
}

fn profile_edits(storage: &Storage) -> Map<String, Value> {
    match storage.settings.get(PROFILE_EDITS_SETTING) {
        Some(Value::Object(edits)) => edits,
        _ => Map::new(),
    }
}

fn existing_profile(edits: &Map<String, Value>, profile: Profile) -> Profile {
    if matches!(profile, Profile::Custom(_)) && custom_name(edits, profile).is_none() {
        Profile::General
    } else {
        profile
    }
}

fn valid_custom_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.trim().chars().count() <= 40
        && !name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
}

fn custom_name(edits: &Map<String, Value>, profile: Profile) -> Option<&str> {
    edits
        .get(&format!("{}.name", profile.key()))
        .and_then(Value::as_str)
        .filter(|name| valid_custom_name(name))
}

fn custom_profiles(edits: &Map<String, Value>) -> impl Iterator<Item = (u32, &str)> {
    edits.iter().filter_map(|(key, value)| {
        let Profile::Custom(id) = Profile::parse(key.strip_suffix(".name")?)? else {
            return None;
        };
        let name = value.as_str().filter(|name| valid_custom_name(name))?;
        Some((id, name))
    })
}

/// The new profile and its updated settings map, ready to save.
pub fn add_profile(storage: &Storage, name: &str) -> Result<(Profile, Value), String> {
    if !valid_custom_name(name) {
        return Err(
            "Enter a name of 1 to 40 characters without line breaks or control characters.".into(),
        );
    }
    let name = name.trim();
    let mut edits = profile_edits(storage);
    let lower = name.to_lowercase();
    if Profile::ALL
        .into_iter()
        .any(|p| p.label().to_lowercase() == lower)
        || custom_profiles(&edits).any(|(_, name)| name.to_lowercase() == lower)
    {
        return Err("A cleanup profile already has that name.".into());
    }
    // Keep the last assigned ID so adding a profile cannot revive a deleted selection.
    let last_assigned = edits
        .get(LAST_CUSTOM_ID_FIELD)
        .and_then(Value::as_str)
        .and_then(|id| id.parse::<u32>().ok());
    let id = edits
        .keys()
        .filter_map(|key| match Profile::parse(key.split_once('.')?.0)? {
            Profile::Custom(id) => Some(id),
            _ => None,
        })
        .chain(last_assigned)
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .ok_or("No cleanup profile IDs remain.")?;
    let profile = Profile::Custom(id);
    edits.insert(
        format!("{}.name", profile.key()),
        Value::String(name.to_owned()),
    );
    edits.insert(LAST_CUSTOM_ID_FIELD.into(), Value::String(id.to_string()));
    Ok((profile, Value::Object(edits)))
}

/// The settings map with this custom profile's name and edits removed.
pub fn remove_profile(storage: &Storage, profile: Profile) -> Result<Value, String> {
    if !matches!(profile, Profile::Custom(_)) {
        return Err("Built-in cleanup profiles cannot be deleted.".into());
    }
    let mut edits = profile_edits(storage);
    if custom_name(&edits, profile).is_none() {
        return Err("That cleanup profile no longer exists.".into());
    }
    let prefix = format!("{}.", profile.key());
    edits.retain(|key, _| !key.starts_with(&prefix));
    Ok(Value::Object(edits))
}

/// The stored changes with `tuned` in place of what they hold for its profile. A field with the
/// factory value is dropped, so resetting a profile keeps just its name.
pub fn edits_with(storage: &Storage, tuned: &Tuned) -> Value {
    let mut edits = profile_edits(storage);
    for (key, value) in tuned.edits() {
        match value {
            Some(value) => {
                edits.insert(key, Value::String(value));
            }
            None => {
                edits.remove(&key);
            }
        }
    }
    Value::Object(edits)
}

/// The prompt family of a local cleanup model, by its catalog id or file name.
pub fn family_of(model: &str) -> PromptFamily {
    let name = if model.ends_with(".gguf") {
        model.to_owned()
    } else {
        format!("{model}.gguf")
    };
    PromptFamily::from_model_name(&name).unwrap_or(PromptFamily::Qwen35)
}

/// The first configured destination determines which controls and timeouts apply.
pub fn uses_endpoint(storage: &Storage) -> bool {
    let remote = storage.settings.remote();
    if remote.routes_online_cleanup() {
        return remote
            .routes
            .cleanup
            .first()
            .is_some_and(|id| remote.cleanup_endpoint(id));
    }
    storage
        .settings
        .get("cleanup.llm.provider")
        .is_some_and(|provider| provider.as_str() == Some("endpoint"))
}

/// The cleaner for the provider that the settings name, read at the start of each dictation so
/// a change of provider or profile takes effect on the next one. `None` means the local worker
/// is not running.
pub fn cleaner_for(
    storage: &Storage,
    host: &LlmHost,
    transport: &Arc<dyn Transport>,
) -> Option<Box<dyn Cleaner>> {
    let endpoint = storage
        .settings
        .get("cleanup.llm.provider")
        .is_some_and(|provider| provider.as_str() == Some("endpoint"));
    let remote = storage.settings.remote();
    if remote.routes_online_cleanup() || (remote.enabled && !endpoint) {
        return RoutedCleaner::of(storage, host, transport)
            .map(|cleaner| Box::new(cleaner) as Box<dyn Cleaner>);
    }
    if endpoint {
        return Some(Box::new(EndpointCleaner::from_storage(
            storage,
            Arc::clone(transport),
        )));
    }
    HostCleaner::of(host, profile(storage)).map(|cleaner| Box::new(cleaner) as Box<dyn Cleaner>)
}

/// What a paired computer's try counts as: an error moves on to the next try, an answer ends it. A
/// reply that the computer stopped because it grew too long is an answer.
fn device_answer(attempt: Attempt) -> Result<Attempt, String> {
    match attempt {
        Attempt::Failed(code) if code != LLM_GUARD_REJECTED => {
            Err(format!("could not clean up: {code}"))
        }
        Attempt::TimedOut => Err("timed out during cleanup.".into()),
        done => Ok(done),
    }
}

/// The job of a cleanup on the model of `spec`: the prompt the Prompt sheet shows for it and
/// this profile. Kirinki Edit takes the text alone.
fn cleanup_job(spec: &LlmSpec, profile: &Tuned, text: &str, keep: &[String]) -> LlmWork {
    let system = if corrects_only(spec) {
        String::new()
    } else {
        let family = spec
            .family
            .as_deref()
            .and_then(PromptFamily::parse)
            .unwrap_or_else(|| {
                family_of(&spec.path.file_name().unwrap_or_default().to_string_lossy())
            });
        cleanup_prompt(Target::Local(family), profile, keep).job_system()
    };
    LlmWork::Cleanup {
        system,
        user: text.to_owned(),
        max_tokens: max_tokens(text),
        limit_reply: true,
    }
}

/// The worker behind [`LlmHost`], with the load that brings its model back after an idle unload.
#[derive(Clone)]
pub struct HostCleaner {
    client: LlmClient,
    spec: LlmSpec,
    profile: Tuned,
    language: String,
    /// An English-only choice can switch models between jobs.
    routed: bool,
}

/// Whether `spec` loads Kirinki Edit, which only corrects plain English.
fn corrects_only(spec: &LlmSpec) -> bool {
    spec.path
        .file_name()
        .is_some_and(|name| name.to_string_lossy() == llm_file(LLM_EDIT))
}

fn english_only(spec: &LlmSpec) -> bool {
    corrects_only(spec)
        || loaded_name(spec).is_some_and(|name| family_of(&name) == PromptFamily::S1Mini)
}

// A directly selected S1-mini stays selected for English, even if Kirinki
// is installed. For other languages both choices need a multilingual model.
fn cleanup_target(
    spec: &LlmSpec,
    profile: &Tuned,
    language: &str,
    has: impl Fn(&str) -> bool,
) -> Option<LlmSpec> {
    if !corrects_only(spec) && (language == "en" || !english_only(spec)) {
        return Some(spec.clone());
    }
    correction_model(profile, language, has).map(|id| with_model(spec, id))
}

/// The name the worker reports for the model of `spec`: its file without the extension.
fn loaded_name(spec: &LlmSpec) -> Option<String> {
    spec.path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
}

/// `spec` with the file of model `id` in the same folder.
fn with_model(spec: &LlmSpec, id: &str) -> LlmSpec {
    LlmSpec {
        path: spec.path.with_file_name(llm_file(id)),
        ..spec.clone()
    }
}

struct RoutedCleaner {
    transport: Arc<dyn Transport>,
    routing: crate::remote_jobs::Routing,
    /// This computer, started only when a cleanup falls back to it.
    host: LlmHost,
    /// Online cleanup at its own address and model, apart from Settings > Cleanup.
    online: EndpointCleaner,
    online_model: String,
    /// The file of the free model list, which keeps the last time of each online model.
    speeds: std::path::PathBuf,
    spec: LlmSpec,
    profile: Tuned,
    language: String,
    notice: std::sync::Mutex<Option<String>>,
}

/// How long a fallback waits for this computer's worker to start and load its model.
const LOCAL_START: Duration = Duration::from_secs(20);

impl RoutedCleaner {
    fn of(storage: &Storage, host: &LlmHost, transport: &Arc<dyn Transport>) -> Option<Self> {
        let values = storage.settings.values();
        let id = values
            .get("cleanup.llm.modelId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let entry = hushpen_core::catalog::embedded().chosen_llm(id)?;
        let profile = profile(storage);
        let text = |key: &str| {
            values
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let url = Service::parse(&text("cleanup.online.service")).url(&text("cleanup.online.url"));
        let online_model = text("cleanup.online.model");
        let online = EndpointCleaner::new(
            Arc::clone(transport),
            crate::net::endpoint::Config {
                key: storage.secrets.online_api_key(&url),
                url,
                model: online_model.clone(),
                timeout: Duration::ZERO,
            },
        )
        .with_profile(profile.clone());
        Some(Self {
            routing: crate::remote_jobs::Routing::from_storage(storage),
            transport: Arc::clone(transport),
            host: host.clone(),
            online,
            online_model,
            speeds: crate::online_models::path(&storage.data),
            spec: LlmSpec {
                // Older hosts still take their GPU setting from the client.
                gpu: true,
                ..LlmSpec::new(storage.data.llm_models_dir().join(llm_file(&entry.id)))
            },
            profile,
            language: String::new(),
            notice: std::sync::Mutex::default(),
        })
    }

    /// This computer's worker for a fallback: started now if a server or online cleanup came
    /// first, and given up to [`LOCAL_START`] to load its model.
    fn local(&self, token: &CancelToken) -> Option<HostCleaner> {
        let (client, spec) = self.host.ensure_started()?;
        let wake = client.clone();
        token.on_cancel(move || wake.wake_waiters());
        client.wait_for(LOCAL_START, |status| {
            token.is_cancelled()
                || status.model.is_some()
                || matches!(status.state, LlmState::Ready | LlmState::Stopped)
        });
        Some(HostCleaner {
            client,
            routed: english_only(&spec),
            spec,
            profile: self.profile.clone(),
            language: self.language.clone(),
        })
    }

    /// The load another device gets for a cleanup. It picks from its own files.
    fn cleanup_spec(&self) -> LlmSpec {
        cleanup_target(&self.spec, &self.profile, &self.language, |_| true)
            .unwrap_or_else(|| with_model(&self.spec, LLM_GENERAL))
    }

    fn work(
        &self,
        spec: LlmSpec,
        work: LlmWork,
        timeout: Duration,
        token: &CancelToken,
        online: impl Fn(&EndpointCleaner) -> Attempt,
        on_this: impl Fn(&HostCleaner) -> Attempt,
    ) -> Attempt {
        use hushpen_core::remote::ModelKind;
        use hushpen_engine::{EngineLog, Link, RemoteSpec, Timing};
        let result = self.routing.run_with_endpoints(
            ModelKind::Cleanup,
            token,
            |device, stream| {
                let control = stream.control();
                let client = LlmClient::start_link(
                    Link::Remote(
                        RemoteSpec::new(stream, hushpen_remote::WorkerKind::Cleanup)
                            .with_unload_rule(device.unload_rule),
                    ),
                    Timing::llm(),
                    EngineLog::discard(),
                );
                let cleaner = HostCleaner {
                    client: client.clone(),
                    spec: spec.clone(),
                    profile: self.profile.clone(),
                    language: self.language.clone(),
                    routed: false,
                };
                let loading = client.load_model(spec.clone());
                let cancel = client.clone();
                let loaded = crate::remote_jobs::wait_load(
                    token,
                    move || {
                        cancel.abort_load();
                        let _ = control.shutdown();
                    },
                    |wait| loading.wait_timeout(wait),
                );
                let attempt = match loaded {
                    Some(Ok(_)) if !token.is_cancelled() => {
                        device_answer(cleaner.work(work.clone(), timeout, token, true))
                    }
                    Some(Err(failure)) => Err(crate::remote_jobs::load_failed("AI", &failure)),
                    _ => Err("did not load the AI model in time.".into()),
                };
                client.shutdown();
                attempt
            },
            |id| {
                let started = Instant::now();
                let custom;
                let cleaner = if id == ONLINE {
                    &self.online
                } else {
                    let config = self.routing.endpoint_config(id, ModelKind::Cleanup)?;
                    custom = EndpointCleaner::new(Arc::clone(&self.transport), config)
                        .with_profile(self.profile.clone());
                    &custom
                };
                match online(cleaner) {
                    Attempt::Failed(code) if cleaner.refused() => {
                        Err(format!("{}{code}", crate::remote_jobs::REFUSED))
                    }
                    Attempt::Failed(code) => Err(format!("could not clean up: {code}")),
                    Attempt::TimedOut => Err("timed out during cleanup.".into()),
                    done => {
                        if id == ONLINE && matches!(done, Attempt::Remote { .. }) {
                            let ms =
                                u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
                            crate::online_models::note_speed(&self.speeds, &self.online_model, ms);
                        }
                        Ok(done)
                    }
                }
            },
            || {
                let Some(local) = self.local(token) else {
                    return Attempt::Failed(LLM_UNAVAILABLE.into());
                };
                match local.prepare(token, &Progress::default()) {
                    Ok(()) => on_this(&local),
                    Err(code) => Attempt::Failed(code),
                }
            },
            |notice| *self.notice.lock().unwrap_or_else(|p| p.into_inner()) = Some(notice),
        );
        result.unwrap_or_else(|_| {
            if token.is_cancelled() {
                Attempt::Cancelled
            } else {
                Attempt::Failed(LLM_UNAVAILABLE.into())
            }
        })
    }
}

impl Cleaner for RoutedCleaner {
    fn set_profile(&mut self, profile: Tuned) {
        self.online.set_profile(profile.clone());
        self.profile = profile;
    }

    fn set_language(&mut self, language: &str) {
        self.language = language.to_owned();
    }

    fn eager(&self) -> bool {
        !english_only(&self.spec)
    }

    fn notice(&self) -> Option<String> {
        self.notice
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    fn prepare(&self, _: &CancelToken, _: &Progress) -> Result<(), String> {
        Ok(())
    }
    fn clean(
        &self,
        text: &str,
        keep: &[String],
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        let spec = self.cleanup_spec();
        let work = cleanup_job(&spec, &self.profile, text, keep);
        self.work(
            spec,
            work,
            timeout,
            token,
            |cleaner| cleaner.clean(text, keep, timeout, token),
            |local| local.clean(text, keep, timeout, token),
        )
    }
    fn edit(
        &self,
        instruction: &str,
        selection: &str,
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        let spec = if english_only(&self.spec) {
            with_model(&self.spec, LLM_GENERAL)
        } else {
            self.spec.clone()
        };
        self.work(
            spec,
            LlmWork::Command {
                instruction: instruction.to_owned(),
                selection: selection.to_owned(),
                max_tokens: edit_max_tokens(selection),
            },
            timeout,
            token,
            |cleaner| cleaner.edit(instruction, selection, timeout, token),
            |local| local.edit(instruction, selection, timeout, token),
        )
    }
}

impl HostCleaner {
    /// `None` while AI cleanup is off or has no verified model, so no worker runs.
    pub fn of(host: &LlmHost, profile: Tuned) -> Option<Self> {
        let (client, spec) = host.running()?;
        Some(Self {
            client,
            routed: english_only(&spec),
            spec,
            profile,
            language: String::new(),
        })
    }

    /// The load of a cleanup, or `None` when no model on disk can do it.
    fn target(&self) -> Option<LlmSpec> {
        if !self.routed {
            return Some(self.spec.clone());
        }
        cleanup_target(&self.spec, &self.profile, &self.language, |id| {
            model_files::is_verified(&self.spec.path.with_file_name(llm_file(id)))
        })
    }

    fn load(&self, spec: LlmSpec) -> Result<LlmLoaded, String> {
        self.client
            .load_model(spec)
            .wait()
            .map_err(|failure| failure.code)
    }
}

impl Cleaner for HostCleaner {
    fn set_profile(&mut self, profile: Tuned) {
        self.profile = profile;
    }

    fn set_language(&mut self, language: &str) {
        self.language = language.to_owned();
    }

    fn eager(&self) -> bool {
        !self.routed
    }

    fn prepare(&self, token: &CancelToken, _progress: &Progress) -> Result<(), String> {
        if token.is_cancelled() {
            return Ok(());
        }
        let Some(target) = self.target() else {
            return Err(LLM_UNAVAILABLE.to_owned());
        };
        let status = self.client.status();
        // A routed worker can hold the model of the last job.
        if status.model.is_some() && (!self.routed || status.model == loaded_name(&target)) {
            return Ok(());
        }
        match status.state {
            // The worker dropped the model after the idle time. Loading it here keeps the load
            // out of the cleanup timeout.
            LlmState::Ready => self.load(target).map(drop),
            // A first load can take a minute (a Metal shader compile). The dictation takes the
            // rule text now; the supervisor keeps loading, and the next dictation uses the model.
            LlmState::Starting | LlmState::Loading | LlmState::Backoff | LlmState::Stopped => {
                Err(LLM_UNAVAILABLE.to_owned())
            }
        }
    }
    fn clean(
        &self,
        text: &str,
        keep: &[String],
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        let Some(target) = self.target() else {
            return Attempt::Failed(LLM_UNAVAILABLE.into());
        };
        let work = cleanup_job(&target, &self.profile, text, keep);
        self.work(work, timeout, token, false)
    }

    fn edit(
        &self,
        instruction: &str,
        selection: &str,
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        if self.routed {
            // Kirinki Edit takes no instruction.
            let general = with_model(&self.spec, LLM_GENERAL);
            if !model_files::is_verified(&general.path) {
                return Attempt::Failed(LLM_UNAVAILABLE.into());
            }
            if self.client.status().model != loaded_name(&general)
                && let Err(code) = self.load(general)
            {
                return Attempt::Failed(code);
            }
        }
        self.work(
            LlmWork::Command {
                instruction: instruction.to_owned(),
                selection: selection.to_owned(),
                max_tokens: edit_max_tokens(selection),
            },
            timeout,
            token,
            false,
        )
    }
}

impl HostCleaner {
    fn work(&self, work: LlmWork, timeout: Duration, token: &CancelToken, remote: bool) -> Attempt {
        let started = Instant::now();
        let cleanup = match &work {
            LlmWork::Cleanup { system, user, .. } => Some((system.clone(), user.clone())),
            LlmWork::Command { .. } => None,
        };
        let finish = |text: String| match &cleanup {
            Some((system, user)) => finish_cleanup(system, user, text),
            None => text,
        };
        let handle = self.client.run(work);
        let id = handle.id();
        // on_cancel holds one hook: a second hook on this token while we wait would leave the
        // untimed wait below with no way to wake on cancel.
        token.on_cancel(handle.cancel_hook());
        let outcome = if timeout.is_zero() {
            let outcome = handle.wait();
            if token.is_cancelled() {
                return Attempt::Cancelled;
            }
            Some(outcome)
        } else {
            handle.wait_timeout(timeout)
        };
        match outcome {
            Some(LlmOutcome::Done(done)) if remote => Attempt::Remote {
                text: finish(done.text),
                compute_ms: done.stats.ms,
                wall_ms: elapsed_ms(started),
            },
            Some(LlmOutcome::Done(done)) => Attempt::Done(finish(done.text)),
            Some(LlmOutcome::Cancelled) => Attempt::Cancelled,
            Some(LlmOutcome::Failed(failure)) => Attempt::Failed(failure.code),
            None => {
                // The old text stays now; the worker settles the cancel on its own time.
                self.client.cancel(id);
                if token.is_cancelled() {
                    Attempt::Cancelled
                } else {
                    Attempt::TimedOut
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::error::{LLM_CRASHED, LLM_LOAD_FAILED};
    use std::sync::Mutex;

    struct Fake {
        prepare: Result<(), String>,
        attempt: Attempt,
        seen: Mutex<Vec<String>>,
        kept: Mutex<Vec<String>>,
        edits: Mutex<Vec<(String, String)>>,
        phase_during_clean: Mutex<Option<Phase>>,
        progress: Mutex<Option<std::sync::Arc<Progress>>>,
    }

    impl Fake {
        fn answering(attempt: Attempt) -> Self {
            Self {
                prepare: Ok(()),
                attempt,
                seen: Mutex::default(),
                kept: Mutex::default(),
                edits: Mutex::default(),
                phase_during_clean: Mutex::default(),
                progress: Mutex::default(),
            }
        }
    }

    impl Cleaner for Fake {
        fn prepare(&self, _: &CancelToken, progress: &Progress) -> Result<(), String> {
            assert_eq!(progress.get(), Some(Phase::Preparing));
            self.prepare.clone()
        }

        fn clean(&self, text: &str, keep: &[String], _: Duration, _: &CancelToken) -> Attempt {
            self.seen.lock().unwrap().push(text.to_owned());
            *self.kept.lock().unwrap() = keep.to_vec();
            if let Some(progress) = &*self.progress.lock().unwrap() {
                *self.phase_during_clean.lock().unwrap() = progress.get();
            }
            self.attempt.clone()
        }

        fn edit(
            &self,
            instruction: &str,
            selection: &str,
            _: Duration,
            _: &CancelToken,
        ) -> Attempt {
            self.edits
                .lock()
                .unwrap()
                .push((instruction.to_owned(), selection.to_owned()));
            self.attempt.clone()
        }
    }

    /// The cleanup budget of every test call; the fakes answer at once, so it never runs out.
    const TIMEOUT: Duration = Duration::from_secs(3);

    const RULE: &str = "So I think we should meet on Tuesday, no wait, Wednesday at three PM.";

    fn go(fake: &Fake) -> Option<Record> {
        run(
            Some(fake),
            RULE,
            &[],
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
    }

    #[test]
    fn a_good_answer_is_used() {
        let fake = Fake::answering(Attempt::Done(
            "I think we should meet on Wednesday at 3 PM.".into(),
        ));
        let record = go(&fake).unwrap();
        assert_eq!(record.outcome, Outcome::Used);
        assert_eq!(
            record.text.as_deref(),
            Some("I think we should meet on Wednesday at 3 PM.")
        );
        assert_eq!(record.code, "OK");
        assert_eq!(*fake.seen.lock().unwrap(), [RULE]);
    }

    #[test]
    fn the_progress_reads_cleaning_while_the_job_runs_and_nothing_after() {
        let progress = std::sync::Arc::new(Progress::default());
        let fake = Fake::answering(Attempt::Done(
            "So I think we should meet on Wednesday.".into(),
        ));
        *fake.progress.lock().unwrap() = Some(progress.clone());
        run(
            Some(&fake),
            RULE,
            &[],
            TIMEOUT,
            &CancelToken::default(),
            &progress,
        );
        assert_eq!(
            *fake.phase_during_clean.lock().unwrap(),
            Some(Phase::Cleaning)
        );
        assert_eq!(progress.get(), None);
    }

    #[test]
    fn a_poem_is_rejected_by_the_guard() {
        let fake = Fake::answering(Attempt::Done("Soft paws on moonlit halls.".into()));
        let record = go(&fake).unwrap();
        assert_eq!(record.outcome, Outcome::GuardRejected);
        assert_eq!(record.text, None);
        assert_eq!(record.code, "LLM_GUARD_REJECTED");
    }

    #[test]
    fn empty_output_is_rejected_by_the_guard() {
        let record = go(&Fake::answering(Attempt::Done("  ".into()))).unwrap();
        assert_eq!(record.outcome, Outcome::GuardRejected);
    }

    #[test]
    fn a_timeout_gives_the_timeout_outcome() {
        let record = go(&Fake::answering(Attempt::TimedOut)).unwrap();
        assert_eq!(record.outcome, Outcome::Timeout);
        assert_eq!(record.code, "LLM_TIMEOUT");
    }

    #[test]
    fn a_crash_gives_the_error_outcome_with_its_code() {
        let record = go(&Fake::answering(Attempt::Failed(LLM_CRASHED.into()))).unwrap();
        assert_eq!(record.outcome, Outcome::Error);
        assert_eq!(record.code, "LLM_CRASHED");
    }

    #[test]
    fn a_failed_load_gives_an_error_and_no_job_is_run() {
        let mut fake = Fake::answering(Attempt::Done("never".into()));
        fake.prepare = Err(LLM_LOAD_FAILED.into());
        let record = go(&fake).unwrap();
        assert_eq!(record.outcome, Outcome::Error);
        assert_eq!(record.code, "LLM_LOAD_FAILED");
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn a_reply_a_paired_computer_stopped_for_its_length_is_its_answer() {
        let stopped = Attempt::Failed(LLM_GUARD_REJECTED.into());
        assert_eq!(device_answer(stopped.clone()), Ok(stopped));
        assert!(device_answer(Attempt::Failed(LLM_CRASHED.into())).is_err());
        assert!(device_answer(Attempt::TimedOut).is_err());
    }

    #[test]
    fn a_worker_that_is_down_gives_unavailable() {
        let mut fake = Fake::answering(Attempt::Done("never".into()));
        fake.prepare = Err(LLM_UNAVAILABLE.into());
        let record = go(&fake).unwrap();
        assert_eq!(record.outcome, Outcome::Unavailable);
        assert_eq!(record.code, "LLM_UNAVAILABLE");
    }

    #[test]
    fn no_worker_at_all_gives_unavailable() {
        let record = run(
            None,
            RULE,
            &[],
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(record.outcome, Outcome::Unavailable);
        assert_eq!(record.code, "LLM_UNAVAILABLE");
    }

    #[test]
    fn a_cancelled_step_gives_no_record() {
        let token = CancelToken::default();
        token.cancel();
        let fake = Fake::answering(Attempt::Done("never".into()));
        let progress = Progress::default();
        assert_eq!(
            run(Some(&fake), RULE, &[], TIMEOUT, &token, &progress),
            None
        );
        assert!(fake.seen.lock().unwrap().is_empty());
        assert_eq!(progress.get(), None);
        assert_eq!(
            run(
                Some(&Fake::answering(Attempt::Cancelled)),
                RULE,
                &[],
                TIMEOUT,
                &CancelToken::default(),
                &progress
            ),
            None
        );
    }

    #[test]
    fn the_provider_setting_picks_the_cleaner() {
        use crate::net::endpoint::UreqTransport;
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let data = hushpen_store::data_dir::DataDir::open(tmp.path().join("data")).unwrap();
        let storage = crate::storage::open(data).unwrap();
        let host = LlmHost::with_program(&storage.data, std::path::PathBuf::from("/bin/false"));
        let transport: Arc<dyn Transport> = Arc::new(UreqTransport);

        assert!(cleaner_for(&storage, &host, &transport).is_none());

        storage
            .settings
            .set("cleanup.llm.provider", json!("endpoint"))
            .unwrap();
        let cleaner =
            cleaner_for(&storage, &host, &transport).expect("the endpoint needs no worker");
        // No URL is set, so the request is refused before any socket opens.
        let attempt = cleaner.clean("hello", &[], TIMEOUT, &CancelToken::default());
        assert_eq!(attempt, Attempt::Failed("ENDPOINT_FAILED".into()));
    }

    #[test]
    fn remote_cleanup_needs_no_local_weights_and_never_starts_a_local_worker() {
        use serde_json::json;
        let directory = tempfile::tempdir().unwrap();
        let data = hushpen_store::data_dir::DataDir::open(directory.path().join("data")).unwrap();
        let storage = crate::storage::open(data).unwrap();
        storage.settings.set("remote.enabled", json!(true)).unwrap();
        storage
            .settings
            .set("remote.noLocalModels", json!(true))
            .unwrap();
        let host = LlmHost::with_program(&storage.data, directory.path().join("missing-worker"));
        let cleaner = RoutedCleaner::of(
            &storage,
            &host,
            &(Arc::new(crate::net::endpoint::UreqTransport) as Arc<dyn Transport>),
        )
        .expect("a remote route needs no local file");
        assert!(cleaner.spec.gpu);
        assert_eq!(
            cleaner.clean("hello", &[], TIMEOUT, &CancelToken::default()),
            Attempt::Failed(LLM_UNAVAILABLE.into())
        );
        assert!(host.client().is_none());
    }

    #[test]
    fn an_answer_that_drops_a_dictionary_word_is_rejected_and_the_word_reaches_the_model() {
        let fake = Fake::answering(Attempt::Done("Meet on Wednesday at three.".into()));
        let rule = "Meet on Wednesbury at three.";
        let keep = ["Wednesbury".to_owned()];
        let record = run(
            Some(&fake),
            rule,
            &keep,
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(record.outcome, Outcome::GuardRejected);
        assert_eq!(record.text, None);
        assert_eq!(*fake.kept.lock().unwrap(), keep);
        let kept = Fake::answering(Attempt::Done("Meet on Wednesbury at 3.".into()));
        let record = run(
            Some(&kept),
            rule,
            &keep,
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(record.outcome, Outcome::Used);
    }

    fn edit(fake: &Fake) -> Option<Record> {
        run_edit(
            Some(fake),
            "make this formal",
            "hey can you send me the file",
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
    }

    #[test]
    fn an_edit_gives_the_instruction_and_the_selection_to_the_model() {
        let fake = Fake::answering(Attempt::Done("Could you please send me the file?".into()));
        let record = edit(&fake).unwrap();
        assert_eq!(record.outcome, Outcome::Used);
        assert_eq!(
            record.text.as_deref(),
            Some("Could you please send me the file?")
        );
        assert_eq!(
            *fake.edits.lock().unwrap(),
            [(
                "make this formal".to_owned(),
                "hey can you send me the file".to_owned()
            )]
        );
    }

    #[test]
    fn an_edit_that_fails_or_is_refused_has_no_text() {
        for (attempt, outcome) in [
            (Attempt::TimedOut, Outcome::Timeout),
            (Attempt::Failed(LLM_CRASHED.into()), Outcome::Error),
            (Attempt::Done("  ".into()), Outcome::GuardRejected),
            (
                Attempt::Done("I can't help with that.".into()),
                Outcome::GuardRejected,
            ),
        ] {
            let record = edit(&Fake::answering(attempt)).unwrap();
            assert_eq!(record.outcome, outcome);
            assert_eq!(record.text, None);
        }
    }

    #[test]
    fn a_cancelled_edit_gives_no_record() {
        assert_eq!(edit(&Fake::answering(Attempt::Cancelled)), None);
    }

    #[test]
    fn the_edit_budget_is_twice_the_cleanup_budget_up_to_the_ceiling() {
        assert_eq!(edit_max_tokens("hi"), 64);
        assert_eq!(edit_max_tokens(&"a".repeat(100_000)), 1024);
    }

    #[test]
    fn a_dictation_during_the_model_load_does_not_wait_for_it() {
        use hushpen_engine::{EngineLog, Timing};
        // A worker that never says ready stays in the starting state for the whole test.
        let client = LlmClient::start(sleeping_worker(), Timing::llm(), EngineLog::discard());
        assert!(client.wait_for(Duration::from_secs(5), |s| s.pid.is_some()));
        let cleaner = HostCleaner {
            client: client.clone(),
            spec: LlmSpec::new("/nonexistent/model.gguf".into()),
            profile: Tuned::built_in(Profile::General),
            language: String::new(),
            routed: false,
        };
        let (done, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(cleaner.prepare(&CancelToken::default(), &Progress::default()));
        });
        let prepared = answer.recv_timeout(Duration::from_secs(2));
        client.shutdown();
        assert_eq!(
            prepared.expect("prepare returns at once while the model loads"),
            Err(LLM_UNAVAILABLE.to_owned())
        );
    }

    #[test]
    fn cancellation_wakes_startup_and_indefinite_cleanup() {
        let (client, cleaner) = idle_cleaner("s1-mini", Tuned::built_in(Profile::General));
        let token = CancelToken::default();
        let wake = client.clone();
        token.on_cancel(move || wake.wake_waiters());
        let (started, waiting) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| {
                client.wait_for(Duration::from_secs(1), |_| {
                    started.send(()).unwrap();
                    token.is_cancelled()
                })
            });
            waiting.recv().unwrap();
            let start = Instant::now();
            token.cancel();
            assert!(waiter.join().unwrap());
            assert!(start.elapsed() < Duration::from_millis(45));
        });
        let start = Instant::now();
        assert_eq!(
            cleaner.clean("text", &[], Duration::ZERO, &token),
            Attempt::Cancelled
        );
        assert!(start.elapsed() < Duration::from_millis(45));
        client.shutdown();
    }

    fn idle_cleaner(model: &str, profile: Tuned) -> (LlmClient, HostCleaner) {
        use hushpen_engine::{EngineLog, Timing};
        let client = LlmClient::start(sleeping_worker(), Timing::llm(), EngineLog::discard());
        let cleaner = HostCleaner {
            client: client.clone(),
            spec: LlmSpec::new(std::path::PathBuf::from("/models").join(model)),
            profile,
            language: String::new(),
            routed: false,
        };
        (client, cleaner)
    }

    fn sleeping_worker() -> hushpen_engine::ChildSpec {
        #[cfg(unix)]
        return hushpen_engine::ChildSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "exec sleep 30".into()],
        };
        #[cfg(target_os = "windows")]
        hushpen_engine::ChildSpec {
            program: "powershell.exe".into(),
            args: [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ]
            .into_iter()
            .map(Into::into)
            .collect(),
        }
    }

    fn job_system(work: LlmWork) -> String {
        match work {
            LlmWork::Cleanup { system, .. } => system,
            other => panic!("expected a cleanup, got {other:?}"),
        }
    }

    #[test]
    fn a_kirinki_choice_routes_each_job_by_language_and_files_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let stamp = |id: &str| {
            let path = dir.path().join(llm_file(id));
            std::fs::write(&path, b"fake").unwrap();
            model_files::write_stamp(&path, "abc").unwrap();
        };
        let (client, mut cleaner) = idle_cleaner("unused", Tuned::built_in(Profile::General));
        cleaner.spec = LlmSpec::new(dir.path().join(llm_file(LLM_EDIT)));
        cleaner.routed = corrects_only(&cleaner.spec);
        stamp(LLM_EDIT);
        let target = |cleaner: &HostCleaner| cleaner.target().and_then(|spec| loaded_name(&spec));
        cleaner.set_language("en");
        assert_eq!(target(&cleaner).as_deref(), Some(LLM_EDIT));
        let work = cleanup_job(&cleaner.target().unwrap(), &cleaner.profile, "um hi", &[]);
        assert_eq!(job_system(work), "");
        cleaner.set_language("de");
        assert_eq!(target(&cleaner), None);
        stamp(LLM_GENERAL);
        assert_eq!(target(&cleaner).as_deref(), Some(LLM_GENERAL));
        assert!(!cleaner.eager());
        client.shutdown();
    }

    #[test]
    fn direct_s1_mini_waits_for_english_and_falls_back_for_other_languages() {
        use hushpen_core::catalog::LLM_CLEANUP;
        let (client, mut cleaner) =
            idle_cleaner(&llm_file(LLM_CLEANUP), Tuned::built_in(Profile::General));
        cleaner.routed = english_only(&cleaner.spec);
        assert!(!cleaner.eager());
        for language in ["", "de"] {
            cleaner.set_language(language);
            assert!(cleaner.target().is_none());
            let remote =
                cleanup_target(&cleaner.spec, &cleaner.profile, language, |_| true).unwrap();
            assert_eq!(loaded_name(&remote).as_deref(), Some(LLM_GENERAL));
        }
        cleaner.set_language("en");
        assert_eq!(
            loaded_name(&cleaner.target().unwrap()).as_deref(),
            Some(LLM_CLEANUP)
        );
        client.shutdown();
    }

    #[test]
    fn s1_mini_gets_the_control_line_the_prompt_sheet_shows() {
        let mut tuned = Tuned::built_in(Profile::Notes);
        tuned.controls.styling = hushpen_core::llm_prompt::Styling::Casual;
        let (client, cleaner) = idle_cleaner("s1-mini-q4_k_m.gguf", tuned.clone());
        let keep = ["Wednesbury".to_owned()];
        let system = job_system(cleanup_job(&cleaner.spec, &cleaner.profile, "um hi", &keep));
        client.shutdown();
        let shown = cleanup_prompt(Target::Local(PromptFamily::S1Mini), &tuned, &keep);
        assert_eq!(system, shown.job_system());
        assert_eq!(
            system,
            "[Styling: casual] [Structure: lists] [Context: general]"
        );
        assert_eq!(
            PromptFamily::S1Mini.cleanup_prefix(&system),
            format!("{}{system}\n", PromptFamily::S1Mini.prefix(&shown.system()))
        );
    }

    #[test]
    fn qwen_gets_the_profile_prompt_the_prompt_sheet_shows() {
        let mut tuned = Tuned::built_in(Profile::Email);
        tuned.prompt = "Clean the dictation my way.".into();
        let (client, cleaner) = idle_cleaner("Qwen3.5-2B-Q4_K_M.gguf", tuned.clone());
        let keep = ["Zorvath".to_owned()];
        let system = job_system(cleanup_job(
            &cleaner.spec,
            &cleaner.profile,
            "um hi Zorvath",
            &keep,
        ));
        client.shutdown();
        let shown = cleanup_prompt(Target::Local(PromptFamily::Qwen35), &tuned, &keep);
        assert_eq!(system, shown.system());
        assert!(system.starts_with("Clean the dictation my way. These words"));
    }

    #[test]
    fn the_stored_profile_and_its_edits_are_read_from_the_settings() {
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let data = hushpen_store::data_dir::DataDir::open(tmp.path().join("data")).unwrap();
        let storage = crate::storage::open(data).unwrap();
        assert_eq!(profile(&storage), Tuned::built_in(Profile::General));
        storage
            .settings
            .set(PROFILE_SETTING, json!("message"))
            .unwrap();
        storage
            .settings
            .set(
                PROFILE_EDITS_SETTING,
                json!({"message.styling": "casual", "general.prompt": "Other."}),
            )
            .unwrap();
        let tuned = profile(&storage);
        assert_eq!(tuned.profile, Profile::Message);
        assert_eq!(
            tuned.controls.styling,
            hushpen_core::llm_prompt::Styling::Casual
        );
        assert_eq!(tuned.prompt, Profile::Message.prompt());
        assert_eq!(profile_of(&storage, Profile::General).prompt, "Other.");
        assert_eq!(family_of("s1-mini-q4_k_m"), PromptFamily::S1Mini);
        assert_eq!(family_of("qwen3.5-2b"), PromptFamily::Qwen35);
    }

    #[test]
    fn custom_profiles_keep_their_name_and_edits_until_deleted() {
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let data = hushpen_store::data_dir::DataDir::open(tmp.path().join("data")).unwrap();
        let storage = crate::storage::open(data).unwrap();
        assert!(
            storage
                .settings
                .set(PROFILE_SETTING, json!("custom-01"))
                .is_err()
        );
        storage
            .settings
            .set(
                PROFILE_EDITS_SETTING,
                json!({"general.prompt": "Edited General."}),
            )
            .unwrap();

        let (custom, edits) = add_profile(&storage, " Client notes ").unwrap();
        assert_eq!(custom, Profile::Custom(1));
        assert_eq!(profile_of(&storage, custom).profile, Profile::General);
        storage.settings.set(PROFILE_EDITS_SETTING, edits).unwrap();
        storage
            .settings
            .set(PROFILE_SETTING, json!(custom.key()))
            .unwrap();
        assert_eq!(selected_profile(&storage), custom);
        assert_eq!(profile_label(&storage, custom), "Client notes");
        assert_eq!(profile(&storage), Tuned::built_in(custom));
        for name in [
            " ",
            "CLIENT NOTES",
            "GENERAL",
            "Bad\nname",
            &"語".repeat(41),
        ] {
            assert!(add_profile(&storage, name).is_err(), "{name:?}");
        }

        let mut tuned = profile(&storage);
        tuned.prompt = "Format my client notes.".into();
        tuned.controls.styling = hushpen_core::llm_prompt::Styling::Casual;
        let mut edits = edits_with(&storage, &tuned);
        edits["custom-10.name"] = json!("Other notes");
        edits["custom-2.name"] = json!("More notes");
        storage.settings.set(PROFILE_EDITS_SETTING, edits).unwrap();
        assert_eq!(profile(&storage), tuned);
        assert_eq!(
            profiles_with_labels(&storage)
                .skip(Profile::ALL.len())
                .map(|(tuned, label)| (tuned.profile, label))
                .collect::<Vec<_>>(),
            [
                (custom, "Client notes".into()),
                (Profile::Custom(2), "More notes".into()),
                (Profile::Custom(10), "Other notes".into()),
            ]
        );
        let reset = edits_with(&storage, &Tuned::built_in(custom));
        assert_eq!(reset["custom-1.name"], "Client notes");
        assert!(reset.get("custom-1.prompt").is_none());
        assert!(reset.get("custom-1.styling").is_none());

        assert!(remove_profile(&storage, Profile::General).is_err());
        let edits = remove_profile(&storage, custom).unwrap();
        assert!(
            !edits
                .as_object()
                .unwrap()
                .keys()
                .any(|key| key.starts_with("custom-1."))
        );
        assert_eq!(edits["custom-10.name"], "Other notes");
        storage.settings.set(PROFILE_EDITS_SETTING, edits).unwrap();
        assert_eq!(selected_profile(&storage), Profile::General);
        assert_eq!(profile(&storage).prompt, "Edited General.");

        let (higher, edits) = add_profile(&storage, " New notes ").unwrap();
        assert_eq!(higher, Profile::Custom(11));
        storage.settings.set(PROFILE_EDITS_SETTING, edits).unwrap();
        let edits = remove_profile(&storage, higher).unwrap();
        storage.settings.set(PROFILE_EDITS_SETTING, edits).unwrap();
        let (next, _) = add_profile(&storage, "New notes").unwrap();
        assert_eq!(next, Profile::Custom(12));
    }

    /// A model with S1-mini's limit in words: prompt and answer share `context` words, so a long
    /// prompt gets only the first words of its answer, as the 10 minute dictation did.
    struct Limited {
        context: usize,
        seen: Mutex<Vec<String>>,
    }

    impl Cleaner for Limited {
        fn prepare(&self, _: &CancelToken, _: &Progress) -> Result<(), String> {
            Ok(())
        }
        fn clean(&self, text: &str, _: &[String], _: Duration, _: &CancelToken) -> Attempt {
            self.seen.lock().unwrap().push(text.to_owned());
            let words: Vec<&str> = text.split_whitespace().collect();
            let room = self.context.saturating_sub(words.len());
            Attempt::Done(words[..room.min(words.len())].join(" "))
        }
        fn edit(&self, _: &str, _: &str, _: Duration, _: &CancelToken) -> Attempt {
            Attempt::Cancelled
        }
    }

    /// 1395 words, the 10 minute lecture's length.
    fn ten_minutes() -> String {
        "we talked about the plan for the launch today. ".repeat(155)
    }

    fn word_count(text: &str) -> usize {
        text.split_whitespace().count()
    }

    #[test]
    fn a_whole_text_answer_cut_at_the_limit_is_rejected() {
        let limited = Limited {
            context: 1636,
            seen: Mutex::default(),
        };
        let rule = ten_minutes();
        let record = run_piece(
            Some(&limited),
            &rule,
            &[],
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(record.outcome, Outcome::GuardRejected, "241 of 1395 words");
        assert_eq!(
            record.text, None,
            "the rule text is used, never the cut one"
        );
    }

    #[test]
    fn a_ten_minute_dictation_comes_back_whole() {
        let limited = Limited {
            context: 1636,
            seen: Mutex::default(),
        };
        let rule = ten_minutes();
        let record = go_with(&limited, &rule);
        assert_eq!(record.outcome, Outcome::Used);
        assert_eq!(word_count(record.text.as_deref().unwrap()), 1395);
        let seen = limited.seen.lock().unwrap();
        assert!(seen.len() > 1);
        assert!(
            seen.iter()
                .all(|piece| piece.chars().count() <= PIECE_CHARS)
        );
        assert!(
            seen.iter().all(|piece| piece.ends_with('.')),
            "cut at sentence ends"
        );
    }

    fn go_with(cleaner: &dyn Cleaner, rule: &str) -> Record {
        run(
            Some(cleaner),
            rule,
            &[],
            TIMEOUT,
            &CancelToken::default(),
            &Progress::default(),
        )
        .unwrap()
    }

    #[test]
    fn remote_pieces_count_compute_even_when_the_guard_rejects_the_answer() {
        let fake = Fake::answering(Attempt::Remote {
            text: String::new(),
            compute_ms: 20,
            wall_ms: 27,
        });
        let record = go_with(&fake, &ten_minutes());
        let count = fake.seen.lock().unwrap().len() as u64;
        assert!(count > 1);
        assert_eq!(record.timing.compute_ms, Some(count * 20));
        assert_eq!(record.timing.network_ms, Some(count * 7));
    }

    #[test]
    fn a_failed_piece_keeps_its_rule_text_and_the_worker_is_not_asked_again() {
        let fake = Fake::answering(Attempt::Failed(LLM_CRASHED.into()));
        let rule = ten_minutes();
        let record = go_with(&fake, &rule);
        assert_eq!(record.outcome, Outcome::Error);
        assert_eq!(record.text, None);
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_token_budget_follows_the_text_length_within_bounds() {
        assert_eq!(max_tokens("hi"), 32);
        assert_eq!(max_tokens(&"a".repeat(400)), 320);
        assert_eq!(max_tokens(&"a".repeat(100_000)), 1024);
    }
}
