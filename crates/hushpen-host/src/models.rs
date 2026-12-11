//! The `models` session (D-59) and `config/models.json`: the speech and cleanup model the host
//! runs and the Load before you speak switch, so a restart preloads the same model.

use crate::session::{Download, download, fetch_model, host_cores, invalid, model_path, pin};
use crate::{Workers, idle, lock};
use hushpen_core::catalog::{self, ModelKind};
use hushpen_core::memory;
use hushpen_core::protocol::{FrameKind, read_frame, write_json};
use hushpen_core::remote::UnloadRule;
use hushpen_core::remote::manage::{
    HostFile, HostGpu, HostStatus, InMemory, MemoryState, ModelsReply, ModelsRequest, Part, RunOn,
};
use hushpen_engine::gpu_pick::{self, Pick};
use hushpen_engine::{EngineState, Failure, LlmSpec, LlmState, LoadSpec};
use hushpen_remote::RemoteStream;
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Answers one request after another until the app closes the connection.
pub(crate) fn serve(
    mut stream: RemoteStream,
    workers: &Arc<Workers>,
    data: &Path,
) -> io::Result<()> {
    stream.allow_idle_wait()?;
    while let Some(frame) = read_frame(&mut stream).map_err(io::Error::other)? {
        if frame.kind != FrameKind::Json {
            return Err(invalid("expected a models request"));
        }
        let request = serde_json::from_slice(&frame.payload)
            .map_err(|_| invalid("invalid models request"))?;
        let reply = answer(request, workers, data, &download);
        let reply = serde_json::to_value(&reply).map_err(io::Error::other)?;
        write_json(&mut stream, &reply).map_err(io::Error::other)?;
    }
    Ok(())
}

pub(crate) fn answer(
    request: ModelsRequest,
    workers: &Arc<Workers>,
    data: &Path,
    download: Download,
) -> ModelsReply {
    let status = |workers: &Workers| ModelsReply::Status {
        status: status(workers, data),
    };
    let result = match request {
        ModelsRequest::List => Ok(ModelsReply::Files { files: list(data) }),
        ModelsRequest::Download { part, file } => {
            fetch_model(data, &file, kind(part), download).map(|_| ModelsReply::Done)
        }
        ModelsRequest::Delete { part, file } => {
            delete(workers, data, part, &file).map(|()| ModelsReply::Done)
        }
        ModelsRequest::Load { part, file, force } => {
            load(workers, data, part, &file, force).map(|()| status(workers))
        }
        ModelsRequest::Unload { part } => {
            match part {
                Part::Speech => {
                    *lock(&workers.wanted) = None;
                    workers.speech.unload();
                }
                Part::Cleanup => workers.cleanup.unload(),
            }
            Ok(status(workers))
        }
        ModelsRequest::Cancel { part } => {
            match part {
                Part::Speech => workers.speech.abort_load(),
                Part::Cleanup => workers.cleanup.abort_load(),
            }
            Ok(status(workers))
        }
        ModelsRequest::Keep { on, speech } => {
            keep(workers, data, on, speech).map(|()| status(workers))
        }
        ModelsRequest::Status => Ok(status(workers)),
        ModelsRequest::Options { run_on, threads } => {
            set_options(workers, data, run_on, threads).map(|()| status(workers))
        }
        ModelsRequest::Share => crate::share::answer(data, crate::share::Change::None),
        ModelsRequest::ShareSet { on, networks } => {
            crate::share::answer(data, crate::share::Change::Set { on, networks })
        }
        ModelsRequest::ShareAdd { name } => {
            crate::share::answer(data, crate::share::Change::Add(name))
        }
        ModelsRequest::ShareRevoke { name } => {
            crate::share::answer(data, crate::share::Change::Revoke(name))
        }
    };
    result.unwrap_or_else(|problem| ModelsReply::Failed {
        detail: problem.to_string(),
    })
}

fn kind(part: Part) -> ModelKind {
    match part {
        Part::Speech => ModelKind::Speech,
        Part::Cleanup => ModelKind::Cleanup,
    }
}

fn list(data: &Path) -> Vec<HostFile> {
    let catalog = catalog::embedded();
    [
        (Part::Speech, &catalog.whisper),
        (Part::Cleanup, &catalog.llm),
    ]
    .into_iter()
    .flat_map(|(part, entries)| {
        entries
            .iter()
            .flat_map(|entry| &entry.files)
            .filter(move |file| model_path(data, &file.file, kind(part)).is_ok())
            .map(move |file| HostFile {
                part,
                file: file.file.clone(),
            })
    })
    .collect()
}

fn delete(workers: &Workers, data: &Path, part: Part, file: &str) -> io::Result<()> {
    let (folder, pin) = pin(file, kind(part))?;
    let memory = in_memory(workers, &saved(data), part);
    if memory.file.as_deref() == Some(pin.file.as_str())
        && matches!(memory.state, MemoryState::Loaded | MemoryState::Loading)
    {
        return Err(io::Error::other(format!(
            "{} is in memory, unload it first",
            pin.file
        )));
    }
    hushpen_store::model_files::remove(&data.join(folder).join(&pin.file))?;
    if part == Part::Speech
        && lock(&workers.wanted)
            .as_ref()
            .is_some_and(|spec| spec.path.ends_with(&pin.file))
    {
        *lock(&workers.wanted) = None;
    }
    save(data, |saved| {
        if saved.file(part).as_deref() == Some(pin.file.as_str()) {
            *saved.file(part) = None;
        }
    })
}

/// A user's Load: waits for it, then the host runs this model for the part.
fn load(
    workers: &Arc<Workers>,
    data: &Path,
    part: Part,
    file: &str,
    force: bool,
) -> io::Result<()> {
    let path = checked_path(data, part, file, force)?;
    if !workers.claim(part) {
        return Err(io::Error::other(
            "the worker is busy, try again in a moment",
        ));
    }
    let _activity = workers.job_started();
    let loaded = load_claimed(workers, data, part, path);
    match part {
        Part::Speech => workers.speech_busy.store(false, Ordering::Release),
        Part::Cleanup => workers.cleanup_busy.store(false, Ordering::Release),
    }
    loaded?;
    remember(data, part, file);
    Ok(())
}

/// The verified path of `file`, once the 10% memory rule allows its load (`force` skips it).
pub(crate) fn checked_path(
    data: &Path,
    part: Part,
    file: &str,
    force: bool,
) -> io::Result<PathBuf> {
    let path = model_path(data, file, kind(part))?;
    if let Some((total, available)) = memory::system() {
        let need = memory::need_for(&path);
        if !memory::may_load(force, total, available, need) {
            return Err(io::Error::other(memory::refusal(total, available, need)));
        }
    }
    Ok(path)
}

/// Loads `path` on a worker the caller already holds, and waits for it.
pub(crate) fn load_claimed(
    workers: &Workers,
    data: &Path,
    part: Part,
    path: PathBuf,
) -> io::Result<()> {
    let wait = Duration::from_secs(120);
    match part {
        Part::Speech => {
            let spec = speech_spec(workers, data, path);
            let loaded = loaded(workers.speech.load_model(spec.clone()).wait_timeout(wait));
            if loaded.is_ok() {
                *lock(&workers.wanted) = Some(spec);
            }
            loaded
        }
        Part::Cleanup => {
            let (gpu, threads) = options(
                data,
                host_gpu(),
                hushpen_core::threads::auto_threads(host_cores()),
            );
            loaded(
                workers
                    .cleanup
                    .load_model(LlmSpec {
                        gpu,
                        threads,
                        idle: idle(*lock(&workers.cleanup_rule)),
                        ..LlmSpec::new(path)
                    })
                    .wait_timeout(wait),
            )
        }
    }
}

/// The host chooses the processor. Only the thread count can come from the client.
pub(crate) fn options(data: &Path, _gpu: bool, threads: usize) -> (bool, usize) {
    let saved = saved(data);
    let gpu = match saved.run_on {
        RunOn::Auto => host_gpu(),
        RunOn::Gpu { .. } => true,
        RunOn::Cpu => false,
    };
    let threads = saved
        .threads
        .map_or(threads, |chosen| chosen.min(host_cores()));
    (gpu, threads)
}

/// The worker device for `run_on`: `None` is the measured pick. A GPU the host no longer has
/// is refused.
fn pick_for(run_on: RunOn) -> io::Result<Option<Pick>> {
    match run_on {
        RunOn::Auto => Ok(None),
        RunOn::Cpu => Ok(Some(Pick::Cpu)),
        RunOn::Gpu { index } => gpu_pick::gpus()
            .into_iter()
            .find(|gpu| gpu.index == index)
            .map(|gpu| {
                Some(Pick::Gpu {
                    index,
                    name: gpu.name,
                })
            })
            .ok_or_else(|| io::Error::other(format!("this server has no GPU {index}"))),
    }
}

/// Run on and Threads from the app: saved, then both workers start again on that device and
/// the models they held load again. Waits for those loads.
fn set_options(
    workers: &Arc<Workers>,
    data: &Path,
    run_on: RunOn,
    threads: Option<usize>,
) -> io::Result<()> {
    let pick = pick_for(run_on)?;
    if threads.is_some_and(|threads| !(1..=host_cores()).contains(&threads)) {
        return Err(io::Error::other(format!(
            "this server has {} CPU cores",
            host_cores()
        )));
    }
    // Reserve both workers through the restart so no job or second change can slip in.
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        if !workers.speech_busy.swap(true, Ordering::AcqRel) {
            if !workers.cleanup_busy.swap(true, Ordering::AcqRel) {
                break;
            }
            workers.speech_busy.store(false, Ordering::Release);
        }
        if Instant::now() >= until {
            return Err(io::Error::other(
                "the server is busy, try again in a moment",
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let result = apply_options(workers, data, run_on, threads, pick);
    workers.cleanup_busy.store(false, Ordering::Release);
    workers.speech_busy.store(false, Ordering::Release);
    result
}

fn apply_options(
    workers: &Arc<Workers>,
    data: &Path,
    run_on: RunOn,
    threads: Option<usize>,
    pick: Option<Pick>,
) -> io::Result<()> {
    save(data, |saved| {
        saved.run_on = run_on;
        saved.threads = threads;
    })?;
    gpu_pick::set_choice(pick);
    let saved = saved(data);
    let held: Vec<(Part, String)> = [Part::Speech, Part::Cleanup]
        .into_iter()
        .filter_map(|part| {
            let memory = in_memory(workers, &saved, part);
            matches!(memory.state, MemoryState::Loaded | MemoryState::Loading)
                .then_some((part, memory.file?))
        })
        .collect();
    // The keeper must not bring the old load back while the worker starts again.
    *lock(&workers.wanted) = None;
    workers.speech.restart();
    workers.cleanup.restart();
    log::info!("RUN_ON {run_on:?} threads={threads:?} reload={held:?}");
    let failed: Vec<String> = held
        .into_iter()
        .filter_map(|(part, file)| {
            let _activity = workers.job_started();
            checked_path(data, part, &file, true)
                .and_then(|path| load_claimed(workers, data, part, path))
                .err()
                .map(|problem| format!("{file}: {problem}"))
        })
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "could not load again: {}",
            failed.join("; ")
        )))
    }
}

fn loaded<T>(result: Option<Result<T, Failure>>) -> io::Result<()> {
    match result {
        Some(Ok(_)) => Ok(()),
        Some(Err(failure)) => Err(io::Error::other(failure.detail)),
        None => Err(io::Error::other("the model load timed out")),
    }
}

/// Metal, or a Linux build with Vulkan or CUDA: the workers fall back to the CPU by themselves.
fn host_gpu() -> bool {
    hushpen_engine::gpu_available()
}

/// Reuse the last session's thread count so the first dictation need not reload the model.
fn speech_spec(workers: &Workers, data: &Path, path: PathBuf) -> LoadSpec {
    let keep = workers.keep.load(Ordering::Acquire);
    let previous = lock(&workers.wanted)
        .as_ref()
        .map(|spec| (spec.gpu, spec.threads));
    let (gpu, threads) = previous.or(saved(data).speech_options).unwrap_or_else(|| {
        (
            host_gpu(),
            hushpen_core::threads::auto_threads(host_cores()),
        )
    });
    let (gpu, threads) = options(data, gpu, threads);
    LoadSpec {
        path,
        gpu,
        threads,
        idle: idle(workers.session_rule(*lock(&workers.speech_rule))),
        keep,
    }
}

/// The app sends this on start and on each change of the switch or its speech model, so the
/// same request again changes nothing.
fn keep(workers: &Arc<Workers>, data: &Path, on: bool, speech: Option<String>) -> io::Result<()> {
    // Only a file the host has can be the one it preloads.
    if let Some(file) = speech.filter(|file| model_path(data, file, ModelKind::Speech).is_ok()) {
        save(data, |saved| saved.speech = Some(file))?;
    }
    let was_on = workers.keep.swap(on, Ordering::AcqRel);
    save(data, |saved| saved.keep = on)?;
    // D-59: turning the switch off sets the idle rule to unload after 15 minutes.
    let rule = if on {
        UnloadRule::KeepLoaded
    } else {
        UnloadRule::AfterIdle(15)
    };
    if rule.allowed_on(workers.os) {
        workers.set_unload_rule(rule);
    }
    if !on {
        if let Some(spec) = lock(&workers.wanted).as_mut() {
            spec.keep = false;
            spec.idle = idle(rule);
        }
        return Ok(());
    }
    let saved = saved(data);
    let Some(file) = saved.speech.clone() else {
        return Ok(());
    };
    let running = lock(&workers.wanted)
        .as_ref()
        .is_some_and(|spec| spec.path.ends_with(&file));
    let state = in_memory(workers, &saved, Part::Speech).state;
    // A load that runs already answers this request; another one would find the worker busy.
    if was_on && (state == MemoryState::Loading || (running && state == MemoryState::Loaded)) {
        return Ok(());
    }
    load(workers, data, Part::Speech, &file, true)
}

/// At host start: restore the switch and, when it is on, load the saved speech model.
pub fn preload(workers: &Arc<Workers>, data: &Path) {
    let saved = saved(data);
    if !saved.keep {
        return;
    }
    workers.keep.store(true, Ordering::Release);
    workers.set_unload_rule(UnloadRule::KeepLoaded);
    if let Some(file) = saved.speech
        && let Ok(path) = model_path(data, &file, ModelKind::Speech)
    {
        let spec = speech_spec(workers, data, path);
        *lock(&workers.wanted) = Some(spec.clone());
        drop(workers.speech.load_model(spec));
    }
}

fn status(workers: &Workers, data: &Path) -> HostStatus {
    let saved = saved(data);
    let (total, available) = memory::system().unwrap_or((0, 0));
    HostStatus {
        speech: in_memory(workers, &saved, Part::Speech),
        cleanup: in_memory(workers, &saved, Part::Cleanup),
        keep: workers.keep.load(Ordering::Acquire),
        total,
        available,
        gpus: gpu_pick::gpus()
            .into_iter()
            .map(|gpu| HostGpu {
                index: gpu.index,
                name: gpu_pick::display_name(&gpu.name),
                integrated: gpu.integrated,
            })
            .collect(),
        run_on: saved.run_on,
        threads: saved.threads,
        cores: host_cores(),
    }
}

fn in_memory(workers: &Workers, saved: &Saved, part: Part) -> InMemory {
    match part {
        Part::Speech => {
            let status = workers.speech.status();
            let wanted = lock(&workers.wanted).is_some();
            model_memory(
                saved.speech.clone(),
                status.pid,
                status.gpu,
                status.holds_model(),
                status.state == EngineState::Loading,
                matches!(status.state, EngineState::Backoff | EngineState::Stopped),
                status.held_back.filter(|_| wanted),
            )
        }
        Part::Cleanup => cleanup_memory(saved, workers.cleanup.status()),
    }
}

fn cleanup_memory(saved: &Saved, status: hushpen_engine::LlmStatus) -> InMemory {
    model_memory(
        saved.cleanup.clone(),
        status.pid,
        status.gpu,
        status.model.is_some(),
        status.state == LlmState::Loading,
        matches!(status.state, LlmState::Backoff | LlmState::Stopped),
        None,
    )
}

fn model_memory(
    file: Option<String>,
    pid: Option<u32>,
    gpu: bool,
    model: bool,
    loading: bool,
    down: bool,
    held_back: Option<String>,
) -> InMemory {
    let need = file
        .as_deref()
        .map_or(0, |file| memory::need_for(Path::new(file)));
    let bytes = pid.and_then(memory::resident).unwrap_or(0);
    // Resident memory cannot tell a loaded model: a GPU model sits in VRAM and a CPU one is
    // mapped from its file, so the reading can stay far below the need.
    let (state, detail) = if loading {
        (MemoryState::Loading, None)
    } else if down {
        (
            MemoryState::Failed,
            Some("the worker stopped and restarts by itself".to_owned()),
        )
    } else if model {
        (MemoryState::Loaded, None)
    } else {
        (MemoryState::NotLoaded, held_back)
    };
    InMemory {
        file,
        bytes: if state == MemoryState::Loaded {
            bytes
        } else {
            0
        },
        state,
        need,
        detail,
        runs_on: (state == MemoryState::Loaded).then(|| gpu_pick::processor(gpu)),
    }
}

#[derive(Default)]
pub(crate) struct Saved {
    pub(crate) speech: Option<String>,
    pub(crate) cleanup: Option<String>,
    pub(crate) keep: bool,
    /// The GPU and threads of the last speech load a session asked for.
    pub(crate) speech_options: Option<(bool, usize)>,
    /// The owner's Run on and Threads from the server's Details sheet; they win over a load's own.
    pub(crate) run_on: RunOn,
    pub(crate) threads: Option<usize>,
}

impl Saved {
    fn file(&mut self, part: Part) -> &mut Option<String> {
        match part {
            Part::Speech => &mut self.speech,
            Part::Cleanup => &mut self.cleanup,
        }
    }
}

fn state_path(data: &Path) -> PathBuf {
    data.join("config/models.json")
}

pub(crate) fn saved(data: &Path) -> Saved {
    let Ok(text) = std::fs::read_to_string(state_path(data)) else {
        return Saved::default();
    };
    let value: Value = serde_json::from_str(&text).unwrap_or_default();
    let file = |key: &str| value[key].as_str().map(str::to_owned);
    Saved {
        speech: file("speech"),
        cleanup: file("cleanup"),
        keep: value["keep"].as_bool().unwrap_or(false),
        speech_options: value["speech_gpu"].as_bool().zip(
            value["speech_threads"]
                .as_u64()
                .and_then(|threads| usize::try_from(threads).ok()),
        ),
        run_on: serde_json::from_value(value["run_on"].clone()).unwrap_or_default(),
        threads: value["threads"]
            .as_u64()
            .and_then(|threads| usize::try_from(threads).ok()),
    }
}

/// At host start, before the workers spawn: the saved Run on picks their device.
pub fn restore_run_on(asr: PathBuf, data: &Path) {
    gpu_pick::configure(asr);
    match pick_for(saved(data).run_on) {
        Ok(pick) => gpu_pick::set_choice(pick),
        Err(problem) => log::warn!("RUN_ON_IGNORED {problem}"),
    }
}

/// One writer at a time, so two sessions never lose each other's change.
static SAVING: Mutex<()> = Mutex::new(());

fn save(data: &Path, change: impl FnOnce(&mut Saved)) -> io::Result<()> {
    let _one = lock(&SAVING);
    let mut saved = saved(data);
    change(&mut saved);
    let value = json!({
        "speech": saved.speech, "cleanup": saved.cleanup, "keep": saved.keep,
        "speech_gpu": saved.speech_options.map(|(gpu, _)| gpu),
        "speech_threads": saved.speech_options.map(|(_, threads)| threads),
        "run_on": saved.run_on, "threads": saved.threads,
    });
    std::fs::create_dir_all(data.join("config"))?;
    hushpen_store::atomic::write(&state_path(data), value.to_string().as_bytes())
        .map_err(io::Error::other)
}

/// A model loaded for a part becomes the one the host runs and preloads.
pub(crate) fn remember(data: &Path, part: Part, file: &str) {
    if let Err(problem) = save(data, |saved| *saved.file(part) = Some(file.to_owned())) {
        log::warn!("MODELS_SAVE_FAILED {problem}");
    }
}

/// A session's speech load: the file, and the GPU and threads a preload uses after a restart.
pub(crate) fn remember_speech(data: &Path, spec: &LoadSpec, file: &str) {
    let options = (spec.gpu, spec.threads);
    let saved = save(data, |saved| {
        saved.speech = Some(file.to_owned());
        saved.speech_options = Some(options);
    });
    if let Err(problem) = saved {
        log::warn!("MODELS_SAVE_FAILED {problem}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_reports_its_processor_only_while_loaded() {
        let mut status = hushpen_engine::LlmStatus {
            pid: None,
            state: LlmState::Ready,
            model: Some("cleanup".into()),
            backend: None,
            gpu: true,
            unloaded: None,
            restarts: 0,
        };
        let memory = |status| cleanup_memory(&Saved::default(), status);
        for gpu in [true, false] {
            status.gpu = gpu;
            assert_eq!(
                memory(status.clone()).runs_on,
                Some(gpu_pick::processor(gpu))
            );
        }
        status.model = None;
        assert_eq!(memory(status).runs_on, None);
    }

    #[test]
    fn options_wait_for_dictation_to_finish() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        let missing = data.join("missing-worker");
        let workers = Workers::start(missing.clone(), missing, data).unwrap();
        assert!(workers.claim(Part::Speech));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(75));
                workers.speech_busy.store(false, Ordering::Release);
            });
            set_options(&workers, data, RunOn::Auto, Some(1)).unwrap();
            assert!(!workers.speech_busy.load(Ordering::Acquire));
            assert!(!workers.cleanup_busy.load(Ordering::Acquire));
            assert_eq!(saved(data).threads, Some(1));
        });
        workers.shutdown();
    }

    #[test]
    fn keep_forces_keep_loaded_and_unload_clears_the_wanted_model() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        let missing = data.join("missing-worker");
        let workers = Workers::start(missing.clone(), missing, data).unwrap();
        let offline: Download = &|_| Err("offline".to_owned());
        assert_eq!(
            workers.session_rule(UnloadRule::AfterIdle(5)),
            UnloadRule::AfterIdle(5)
        );
        // A speech file the host does not have is never saved as the one it preloads.
        let request = ModelsRequest::Keep {
            on: true,
            speech: Some("ggml-base.bin".into()),
        };
        let reply = answer(request, &workers, data, offline);
        assert!(matches!(reply, ModelsReply::Status { status } if status.keep));
        assert_eq!(
            workers.session_rule(UnloadRule::AfterIdle(5)),
            UnloadRule::KeepLoaded
        );
        assert!(saved(data).keep);
        assert_eq!(saved(data).speech, None);
        let reply = answer(
            ModelsRequest::Cancel { part: Part::Speech },
            &workers,
            data,
            offline,
        );
        assert!(matches!(reply, ModelsReply::Status { .. }));

        *lock(&workers.wanted) = Some(LoadSpec {
            path: data.join("model.bin"),
            gpu: false,
            threads: 1,
            idle: hushpen_core::idle::Idle::KEEP,
            keep: true,
        });
        answer(
            ModelsRequest::Unload { part: Part::Speech },
            &workers,
            data,
            offline,
        );
        assert!(lock(&workers.wanted).is_none());
        workers.shutdown();
    }

    #[test]
    fn a_preload_after_a_restart_uses_host_gpu_and_last_session_threads() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        let missing = data.join("missing-worker");
        let session = LoadSpec {
            path: data.join("model.bin"),
            gpu: !host_gpu(),
            threads: hushpen_core::threads::auto_threads(host_cores()) + 1,
            idle: hushpen_core::idle::Idle::KEEP,
            keep: true,
        };
        remember_speech(data, &session, "model.bin");
        // A new host process: nothing in memory, only the saved file.
        let workers = Workers::start(missing.clone(), missing, data).unwrap();
        let preload = speech_spec(&workers, data, session.path.clone());
        assert_eq!(
            (preload.gpu, preload.threads),
            (host_gpu(), session.threads)
        );
        workers.shutdown();
    }

    #[test]
    fn run_on_and_threads_win_over_every_load_and_survive_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        let set = |run_on: RunOn, threads: Option<usize>| {
            save(data, |saved| {
                saved.run_on = run_on;
                saved.threads = threads;
            })
            .unwrap();
        };
        assert_eq!(options(data, true, 3), (host_gpu(), 3));
        assert_eq!(options(data, false, 3), (host_gpu(), 3));
        set(RunOn::Cpu, Some(1));
        assert_eq!(options(data, true, 3), (false, 1));
        set(RunOn::Gpu { index: 1 }, None);
        assert_eq!(options(data, false, 3), (true, 3));
        // More threads than cores are cut to the cores.
        set(RunOn::Auto, Some(host_cores() + 8));
        assert_eq!(options(data, true, 3), (host_gpu(), host_cores()));
        // A session load saves the app's own choice; the preload builder applies the owner's.
        set(RunOn::Cpu, Some(2));
        let session = LoadSpec {
            path: data.join("model.bin"),
            gpu: true,
            threads: 4,
            idle: hushpen_core::idle::Idle::KEEP,
            keep: false,
        };
        remember_speech(data, &session, "model.bin");
        assert_eq!(saved(data).speech_options, Some((true, 4)));
        assert_eq!(saved(data).run_on, RunOn::Cpu);
        let missing = data.join("missing-worker");
        let workers = Workers::start(missing.clone(), missing, data).unwrap();
        let preload = speech_spec(&workers, data, session.path.clone());
        assert_eq!((preload.gpu, preload.threads), (false, 2.min(host_cores())));
        // A GPU this computer does not have is refused, not saved.
        let reply = answer(
            ModelsRequest::Options {
                run_on: RunOn::Gpu { index: 99 },
                threads: None,
            },
            &workers,
            data,
            &|_| Err("offline".to_owned()),
        );
        assert!(matches!(reply, ModelsReply::Failed { .. }));
        assert_eq!(saved(data).run_on, RunOn::Cpu);
        workers.shutdown();
    }

    /// On a GPU server: `HUSHPEN_HW_BIN` holds the worker binaries, `HUSHPEN_HW_DATA` a data
    /// folder with a verified `models/whisper/<HUSHPEN_HW_MODEL>`. `logs/engine.log` there then
    /// has one LOADED line per device.
    #[test]
    #[ignore = "needs a GPU server, its worker binaries, and a verified speech model"]
    fn run_on_moves_a_loaded_model_to_each_device() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
        let bin = PathBuf::from(var("HUSHPEN_HW_BIN"));
        let data = PathBuf::from(var("HUSHPEN_HW_DATA"));
        let file = var("HUSHPEN_HW_MODEL");
        restore_run_on(bin.join("hushpen-asr"), &data);
        let workers = Workers::start(
            bin.join("hushpen-asr"),
            bin.join("hushpen-llm"),
            &data.join("logs"),
        )
        .unwrap();
        let offline: Download = &|_| Err("offline".to_owned());
        let ask = |request| answer(request, &workers, &data, offline);
        let loaded = |reply: ModelsReply| match reply {
            ModelsReply::Status { status } => status.speech.state == MemoryState::Loaded,
            other => panic!("{other:?}"),
        };
        assert!(loaded(ask(ModelsRequest::Load {
            part: Part::Speech,
            file,
            force: true,
        })));
        let mut choices: Vec<RunOn> = gpu_pick::gpus()
            .iter()
            .map(|gpu| RunOn::Gpu { index: gpu.index })
            .collect();
        assert!(!choices.is_empty(), "no GPU answered the probe");
        choices.push(RunOn::Cpu);
        for run_on in choices {
            let threads = Some(4.min(host_cores()));
            assert!(loaded(ask(ModelsRequest::Options { run_on, threads })));
        }
        assert!(loaded(ask(ModelsRequest::Options {
            run_on: RunOn::Auto,
            threads: None,
        })));
        workers.shutdown();
    }
}
