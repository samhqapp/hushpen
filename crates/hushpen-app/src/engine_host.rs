//! The app's side of the speech engine: starts the `hushpen-asr` child through the
//! supervisor, and loads the model the settings name once the model library has verified it.
//!
//! The UI never loads a model itself. A crash of the child fails the running job and nothing
//! else; the supervisor restarts it and reloads the last model.

use crate::worker_bin::worker_path;
use hushpen_core::remote::ModelKind;
use hushpen_core::threads::resolve_threads;
use hushpen_engine::{ChildSpec, EngineClient, EngineLog, EngineState, LoadSpec, Status, Timing};
use hushpen_store::data_dir::DataDir;
use serde_json::{Map, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The wait before a failed load is tried again without a click. It doubles up to the longest.
const FIRST_RETRY: Duration = Duration::from_secs(30);
const LONGEST_RETRY: Duration = Duration::from_secs(10 * 60);

/// Why the last model load failed. Home shows it instead of a record button that cannot work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadProblem {
    pub model: String,
    pub code: String,
    /// The processor lacks an instruction set the speech engine needs.
    pub unsupported_cpu: bool,
}

/// The load the engine was asked for last.
struct Asked {
    spec: Arc<LoadSpec>,
    auto_language: bool,
    /// When it failed, or `None` while it runs and after it worked.
    failed: Option<Instant>,
    /// How many times in a row it failed.
    failures: u32,
    /// The engine read this file and refused it. Only the user can change that.
    refused: bool,
}

impl Asked {
    fn retry_due(&self, now: Instant) -> bool {
        let wait = FIRST_RETRY
            .saturating_mul(1 << self.failures.saturating_sub(1).min(8))
            .min(LONGEST_RETRY);
        !self.refused
            && self
                .failed
                .is_some_and(|at| now.saturating_duration_since(at) >= wait)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct EngineHost {
    client: EngineClient,
    models_dir: PathBuf,
    /// The catalog default, which a load uses while `dictation.modelId` is empty.
    default_model: String,
    asked: Arc<Mutex<Option<Asked>>>,
    problem: Arc<Mutex<Option<LoadProblem>>>,
}

impl EngineHost {
    /// Starts only the supervisor. The model library starts the child through
    /// `apply_settings` once the file has passed its hash check.
    /// A child that cannot start is retried by the supervisor; this never fails.
    pub fn start(data: &DataDir, default_model: &str) -> Self {
        let log = EngineLog::open(&data.engine_log_path()).unwrap_or_else(|error| {
            log::warn!("ENGINE_LOG_OFF could not open engine.log: {error}");
            EngineLog::discard()
        });
        Self {
            client: EngineClient::start_parked(engine_spec(), Timing::default(), log),
            models_dir: data.whisper_models_dir(),
            default_model: default_model.to_owned(),
            asked: Arc::default(),
            problem: Arc::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn from_client(client: EngineClient, models_dir: PathBuf) -> Self {
        Self {
            client,
            models_dir,
            default_model: String::new(),
            asked: Arc::default(),
            problem: Arc::default(),
        }
    }

    /// The failure of the last model load, until a load works.
    pub fn load_problem(&self) -> Option<LoadProblem> {
        lock(&self.problem).clone()
    }

    pub fn client(&self) -> &EngineClient {
        &self.client
    }

    pub fn status(&self) -> Status {
        self.client.status()
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub fn forget_deleted(&self, id: &str) {
        let mut asked = lock(&self.asked);
        if asked
            .as_ref()
            .is_some_and(|load| hushpen_engine::server::model_name(&load.spec.path) == id)
        {
            *asked = None;
            *lock(&self.problem) = None;
            self.client.unload();
        }
    }

    /// Runs every second. It loads what changed, and tries a failed load again after a while.
    pub fn follow_settings(&self, settings: &Map<String, Value>) {
        let cpus = std::thread::available_parallelism().map_or(2, usize::from);
        if !crate::remote_jobs::local_allowed_for(settings, ModelKind::Speech)
            || wanted_load(settings, &self.models_dir, &self.default_model, cpus)
                .is_some_and(|load| hushpen_store::model_files::is_verified(&load.path))
        {
            self.load(settings, false);
        }
    }

    /// Loads the model, GPU choice, and thread count the settings ask for when they differ from
    /// what the child already holds. The change takes effect in the running child. It follows a
    /// user's step, such as a download, so a load that failed before is tried again at once.
    pub fn apply_settings(&self, settings: &Map<String, Value>) {
        self.load(settings, true);
    }

    fn load(&self, settings: &Map<String, Value>, by_user: bool) {
        if !crate::remote_jobs::local_allowed_for(settings, ModelKind::Speech) {
            let previous = lock(&self.asked).take();
            if previous.is_some() {
                self.client.park();
            }
            *lock(&self.problem) = None;
            return;
        }
        let cpus = std::thread::available_parallelism().map_or(2, usize::from);
        let Some(wanted) = wanted_load(settings, &self.models_dir, &self.default_model, cpus)
        else {
            return;
        };
        let auto_language = wanted.path.to_string_lossy().ends_with(".tzf.gz")
            && settings
                .get("dictation.language")
                .and_then(Value::as_str)
                .is_none_or(|code| {
                    code == hushpen_core::language::AUTO
                        || hushpen_core::language::auto_preferences(code).is_some()
                });
        let wanted = Arc::new(wanted);
        {
            let mut asked = lock(&self.asked);
            let same = asked
                .as_ref()
                .filter(|asked| *asked.spec == *wanted && asked.auto_language == auto_language);
            if let Some(same) = same {
                let again = match same.failed {
                    Some(_) => by_user || same.retry_due(Instant::now()),
                    None => self.held_back_has_room(&wanted),
                };
                if !again {
                    return;
                }
            }
            // A retry without a click keeps the problem on Home until a load works.
            if by_user || same.is_none() {
                *lock(&self.problem) = None;
            }
            *asked = Some(Asked {
                auto_language,
                failures: same.map_or(0, |same| same.failures),
                spec: wanted.clone(),
                failed: None,
                refused: false,
            });
        }
        let handle = self
            .client
            .load_for_dictation((*wanted).clone(), auto_language);
        let asked = Arc::clone(&self.asked);
        let problem = Arc::clone(&self.problem);
        // The wait must not block the UI thread; the outcome needs a log line and the problem.
        std::thread::spawn(move || {
            let outcome = handle.wait();
            let mut asked = lock(&asked);
            let current = asked
                .as_mut()
                .filter(|asked| Arc::ptr_eq(&asked.spec, &wanted));
            match outcome {
                Ok(done) => {
                    log::info!(
                        "ENGINE_MODEL_LOADED model={} gpu={} ms={}",
                        done.model,
                        done.gpu,
                        done.ms
                    );
                    if let Some(current) = current {
                        current.failures = 0;
                        *lock(&problem) = None;
                    }
                }
                Err(failure) => {
                    let Some(current) = current else {
                        return;
                    };
                    log::warn!(
                        "ENGINE_MODEL_FAILED {} {} ({})",
                        failure.code,
                        failure.detail,
                        wanted.path.display()
                    );
                    current.failed = Some(Instant::now());
                    current.failures = current.failures.saturating_add(1);
                    current.refused = failure.code == hushpen_core::error::ENGINE_LOAD_FAILED;
                    *lock(&problem) = Some(LoadProblem {
                        model: model_id(&wanted.path),
                        unsupported_cpu: failure.is_unsupported_cpu(),
                        code: failure.code,
                    });
                }
            }
        });
    }

    /// After a crash the supervisor leaves the model out while memory is short. Nothing else
    /// brings it back, so this says when it fits again.
    fn held_back_has_room(&self, wanted: &LoadSpec) -> bool {
        use hushpen_core::memory;
        let status = self.client.status();
        status.state == EngineState::Ready
            && status.held_back.is_some()
            && memory::system().is_none_or(|(total, available)| {
                memory::room_after_load(total, available, memory::need_for(&wanted.path))
            })
    }

    /// Stops the child. Safe to call twice.
    pub fn shutdown(&self) {
        self.client.shutdown();
    }
}

/// The `hushpen-asr` worker beside the app, with no arguments. Activity Monitor and ps name a
/// process after its executable file, so the engine has a file of its own.
fn engine_spec() -> ChildSpec {
    let program = worker_path("hushpen-asr", "HUSHPEN_ASR_BIN");
    hushpen_engine::gpu_pick::configure(program.clone());
    ChildSpec {
        program,
        args: Vec::<OsString>::new(),
    }
}

/// The same catalog id the speech child reports for this file.
fn model_id(path: &Path) -> String {
    hushpen_engine::model_name(path)
}

/// The load the settings ask for, or `None` while no model is chosen and the catalog has no
/// default. An empty `dictation.modelId` means the catalog default (`default_model`).
pub fn wanted_load(
    settings: &Map<String, Value>,
    models_dir: &Path,
    default_model: &str,
    cpus: usize,
) -> Option<LoadSpec> {
    let chosen = settings
        .get("dictation.modelId")
        .and_then(Value::as_str)
        .map_or("", str::trim);
    let id = if chosen.is_empty() {
        default_model
    } else {
        chosen
    };
    if id.is_empty() {
        return None;
    }
    // The dictation language picks the TinyASR pack.
    let id = hushpen_core::catalog::embedded()
        .whisper(id)
        .filter(|entry| entry.is_tinyasr())
        .and_then(|_| hushpen_engine::speech_choice_in(settings))
        .map_or(id, |entry| entry.id.as_str());
    let use_gpu = settings
        .get("engine.useGpu")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let file = hushpen_core::catalog::embedded().whisper(id).map_or_else(
        || format!("ggml-{id}.bin"),
        |entry| entry.files[0].file.clone(),
    );
    Some(LoadSpec {
        path: models_dir.join(file),
        gpu: use_gpu,
        threads: resolve_threads(settings.get("engine.threads"), cpus),
        idle: hushpen_core::idle::for_worker(
            settings,
            hushpen_core::idle::Worker::Speech,
            hushpen_core::os::Os::current().capabilities(false, false),
        ),
        // Load before you speak is the Keep rule (D-59): no unload, reload at once after a crash.
        keep: hushpen_core::idle::Policy::parse(
            settings.get("engine.idlePolicy").and_then(Value::as_str),
            hushpen_core::os::Os::current().capabilities(false, false),
        ) == hushpen_core::idle::Policy::Keep,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(model: &str, threads: Value, gpu: bool) -> Map<String, Value> {
        let Value::Object(map) = json!({
            "dictation.modelId": model,
            "engine.threads": threads,
            "engine.useGpu": gpu,
        }) else {
            unreachable!()
        };
        map
    }

    fn wanted(settings: &Map<String, Value>, cpus: usize) -> Option<LoadSpec> {
        wanted_load(settings, Path::new("/m"), "", cpus)
    }

    #[test]
    fn the_engine_child_is_the_hushpen_asr_worker_beside_the_app() {
        let spec = engine_spec();
        assert!(spec.args.is_empty(), "{:?}", spec.args);
        if std::env::var_os("HUSHPEN_ASR_BIN").is_none() {
            let exe = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
            let name = format!("hushpen-asr{}", std::env::consts::EXE_SUFFIX);
            assert_eq!(spec.program, exe.with_file_name(name));
        }
    }

    /// A worker in this process that fails each load with the next code, then loads.
    fn host_that_fails_with(codes: Vec<&'static str>, models: &Path) -> EngineHost {
        use hushpen_core::protocol::{PROTOCOL_VERSION, read_frame, write_json};
        let codes = Mutex::new(codes.into_iter());
        let worker = hushpen_engine::InProcess::new(
            move |mut input: Box<dyn std::io::Read + Send>,
                  mut output: Box<dyn std::io::Write + Send>| {
                while let Ok(Some(frame)) = read_frame(&mut input) {
                    let request: Value = serde_json::from_slice(&frame.payload).unwrap();
                    let reply = match request["type"].as_str().unwrap() {
                        "hello" => json!({
                            "type": "ready", "protocol": PROTOCOL_VERSION, "version": "test",
                            "gpu": false
                        }),
                        "ping" => json!({"type": "pong"}),
                        "load_model" => match lock(&codes).next() {
                            // A crash sends no answer. The pipe just ends.
                            Some(hushpen_core::error::ENGINE_CRASHED) => return,
                            Some(code) => json!({"type": "error", "code": code, "detail": "no"}),
                            None => json!({
                                "type": "loaded", "model": "base", "ms": 1, "gpu": false
                            }),
                        },
                        _ => return,
                    };
                    write_json(&mut output, &reply).unwrap();
                }
            },
        );
        let client = EngineClient::start_link(
            hushpen_engine::Link::InProcess(worker),
            Timing::default(),
            EngineLog::discard(),
        );
        EngineHost::from_client(client, models.to_owned())
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The settings of a verified model file in `folder`.
    fn verified_model(folder: &Path) -> Map<String, Value> {
        let settings = settings("base", json!("auto"), false);
        let load = wanted_load(&settings, folder, "", 2).unwrap();
        std::fs::write(&load.path, b"model").unwrap();
        hushpen_store::model_files::write_stamp(&load.path, "hash").unwrap();
        settings
    }

    #[test]
    fn a_failed_load_is_tried_again_after_a_user_step() {
        let folder = tempfile::tempdir().unwrap();
        let settings = verified_model(folder.path());
        let refused = hushpen_core::error::ENGINE_LOAD_FAILED;
        let host = host_that_fails_with(vec![refused], folder.path());
        host.apply_settings(&settings);
        until("the load failed", || host.load_problem().is_some());
        // The timer does not read a refused file again.
        host.follow_settings(&settings);
        assert_eq!(host.load_problem().unwrap().code, refused);
        assert!(lock(&host.asked).as_ref().unwrap().failed.is_some());
        // The file was downloaded again.
        host.apply_settings(&settings);
        until("the model loaded", || host.status().model.is_some());
        until("the problem is gone", || host.load_problem().is_none());
        host.shutdown();
    }

    #[test]
    fn a_load_that_a_crash_cut_short_is_tried_again_by_itself() {
        let folder = tempfile::tempdir().unwrap();
        let settings = verified_model(folder.path());
        let crashed = hushpen_core::error::ENGINE_CRASHED;
        let host = host_that_fails_with(vec![crashed], folder.path());
        host.follow_settings(&settings);
        until("the load failed", || host.load_problem().is_some());
        host.follow_settings(&settings);
        assert!(
            lock(&host.asked).as_ref().unwrap().failed.is_some(),
            "it waits before the next try"
        );
        lock(&host.asked).as_mut().unwrap().failed = Instant::now().checked_sub(FIRST_RETRY);
        host.follow_settings(&settings);
        until("the model loaded", || host.status().model.is_some());
        until("the problem is gone", || host.load_problem().is_none());
        host.shutdown();
    }

    #[test]
    fn the_wait_before_a_retry_doubles_up_to_ten_minutes() {
        let now = Instant::now();
        let mut asked = Asked {
            auto_language: false,
            spec: Arc::new(wanted(&settings("base", json!("auto"), false), 2).unwrap()),
            failed: Some(now),
            failures: 1,
            refused: false,
        };
        for (failures, secs) in [(1, 30), (2, 60), (5, 480), (6, 600), (u32::MAX, 600)] {
            asked.failures = failures;
            assert!(!asked.retry_due(now + Duration::from_secs(secs - 1)));
            assert!(asked.retry_due(now + Duration::from_secs(secs)));
        }
        asked.refused = true;
        assert!(!asked.retry_due(now + LONGEST_RETRY));
    }

    #[test]
    fn no_model_chosen_and_no_default_means_no_load() {
        assert_eq!(wanted(&settings("", json!("auto"), false), 4), None);
    }

    #[test]
    fn an_empty_model_id_uses_the_catalog_default() {
        let spec = wanted_load(
            &settings("", json!("auto"), false),
            Path::new("/m"),
            "base",
            2,
        );
        assert_eq!(spec.unwrap().path, Path::new("/m/ggml-base.bin"));
    }

    #[test]
    fn a_chosen_model_beats_the_default() {
        let spec = wanted_load(
            &settings("tiny.en", json!("auto"), false),
            Path::new("/m"),
            "base",
            2,
        );
        assert_eq!(spec.unwrap().path, Path::new("/m/ggml-tiny.en.bin"));
    }

    #[test]
    fn the_model_id_names_the_ggml_file() {
        let spec = wanted(&settings("tiny.en", json!("auto"), false), 2);
        assert_eq!(spec.unwrap().path, Path::new("/m/ggml-tiny.en.bin"));
        assert_eq!(model_id(Path::new("/m/ggml-tiny.en.bin")), "tiny.en");
    }

    #[test]
    fn speech_models_load_the_catalog_file_and_keep_the_catalog_id() {
        for entry in &hushpen_core::catalog::embedded().whisper {
            let path = Path::new("/m").join(&entry.files[0].file);
            let selected = wanted(&settings(&entry.id, json!("auto"), false), 2).unwrap();
            assert_eq!(selected.path, path, "selected {}", entry.id);
            assert_eq!(model_id(&path), entry.id);
            if entry.is_tinyasr() {
                // The languages of the computer pick the pack.
                continue;
            }
            let default = wanted_load(
                &settings("", json!("auto"), false),
                Path::new("/m"),
                &entry.id,
                2,
            )
            .unwrap();
            assert_eq!(default.path, path, "default {}", entry.id);
        }
    }

    #[test]
    fn the_dictation_language_picks_the_tinyasr_file_and_other_models_stay() {
        use hushpen_core::catalog::{SPEECH_NANO, SPEECH_TINY};
        let file = |model: &str, language: &str| {
            let mut settings = settings(model, json!("auto"), false);
            settings.insert("dictation.language".into(), json!(language));
            let load = wanted_load(&settings, Path::new("/m"), SPEECH_TINY, 2).unwrap();
            model_id(&load.path)
        };
        assert_eq!(file("", "ja"), "tinyasr-ja");
        assert_eq!(file("", "ru"), SPEECH_TINY);
        assert_eq!(file(SPEECH_TINY, "hi"), "tinyasr-hi");
        assert_eq!(file("tinyasr-hi", "auto"), "tinyasr-hi");
        assert_eq!(file(SPEECH_NANO, "hi"), SPEECH_NANO);
    }

    #[test]
    fn auto_threads_follow_the_cpu_count_and_a_number_wins() {
        let auto = wanted(&settings("t", json!("auto"), false), 2).unwrap();
        assert_eq!(auto.threads, 2);
        let set = wanted(&settings("t", json!(3), false), 2).unwrap();
        assert_eq!(set.threads, 3);
    }

    #[test]
    fn the_gpu_setting_is_passed_on() {
        let on = wanted(&settings("t", json!("auto"), true), 2).unwrap();
        assert!(on.gpu);
        let off = wanted(&settings("t", json!("auto"), false), 2).unwrap();
        assert!(!off.gpu);
    }

    #[test]
    fn idle_policy_and_time_reach_the_speech_worker() {
        use hushpen_core::idle::{Idle, IdleAction};
        let mut values = settings("base", json!("auto"), false);
        values.insert("engine.idlePolicy".into(), json!("keep"));
        assert_eq!(wanted(&values, 2).unwrap().idle, Idle::KEEP);
        values.insert("engine.idleMinutes".into(), json!(30));
        values.insert("engine.idlePolicy".into(), json!("unload"));
        let idle = wanted(&values, 2).unwrap().idle;
        assert_eq!((idle.secs, idle.action), (1800, IdleAction::Unload));
        values.insert("engine.idlePolicy".into(), json!("pageout"));
        let idle = wanted(&values, 2).unwrap().idle;
        if !hushpen_core::os::Os::current()
            .capabilities(false, false)
            .page_out
        {
            assert_eq!(idle, Idle::KEEP);
        } else {
            assert_eq!((idle.secs, idle.action), (1800, IdleAction::PageOut));
        }
    }
}
