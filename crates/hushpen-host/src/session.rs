use crate::{Workers, idle, lock};
use hushpen_core::catalog::{self, ModelKind};
use hushpen_core::error;
use hushpen_core::llm_protocol::{LLM_PROTOCOL_VERSION, LlmEvent, LlmRequest};
use hushpen_core::protocol::{Event, FrameKind, PROTOCOL_VERSION, Request, read_frame, write_json};
use hushpen_core::remote::UnloadRule;
use hushpen_core::remote::manage::Part;
use hushpen_engine::{
    ImportSpec, JobOutcome, LlmOutcome, LlmSpec, LlmWork, LoadSpec, TranscribeSpec,
};
use hushpen_remote::{RemoteReader, RemoteStream, RemoteWriter, WorkerKind, read_worker_options};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

type Output = Arc<Mutex<RemoteWriter>>;
mod live;
#[cfg(test)]
mod live_tests;

/// How long a new session waits for the last one on the same worker to close.
const GATE_WAIT: Duration = Duration::from_secs(2);

/// The app opens one session per cleanup, so its next call can arrive while the host still
/// closes the last one. Refusing at once made that call fail with "already serves a client";
/// a short wait lets it through, and a client that really holds the worker is still refused.
fn take_gate(gate: &Mutex<()>, wait: Duration) -> io::Result<Gate<'_>> {
    let until = Instant::now() + wait;
    let mut closing = lock(&CLOSING);
    loop {
        match gate.try_lock() {
            Ok(guard) => return Ok(Gate(Some(guard))),
            Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => {
                // A session's close wakes this at once. A holder outside the sessions sends
                // no wakeup: look again after 20 ms.
                let left = until.saturating_duration_since(Instant::now());
                closing = CLOSED
                    .wait_timeout(closing, left.min(Duration::from_millis(20)))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            Err(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "this worker already serves a client",
                ));
            }
        }
    }
}

static CLOSING: Mutex<()> = Mutex::new(());
static CLOSED: std::sync::Condvar = std::sync::Condvar::new();

/// A session's hold on its worker. Letting go wakes the sessions waiting in [`take_gate`].
#[derive(Debug)]
struct Gate<'a>(Option<std::sync::MutexGuard<'a, ()>>);

impl Drop for Gate<'_> {
    fn drop(&mut self) {
        drop(self.0.take());
        let _closing = lock(&CLOSING);
        CLOSED.notify_all();
    }
}

/// Serves one authenticated connection. Model files stay under the host's data root.
pub fn serve_session(
    mut stream: RemoteStream,
    workers: Arc<Workers>,
    data: &Path,
    rule: UnloadRule,
) -> io::Result<()> {
    let (kind, requested_rule) = read_worker_options(&mut stream)?;
    match kind {
        WorkerKind::Models => return crate::models::serve(stream, &workers, data),
        // The relay loads no model, so no worker is taken and no rule applies.
        WorkerKind::Sync => return crate::relay::serve(stream, data),
        WorkerKind::Speech | WorkerKind::Cleanup => {}
    }
    let rule = requested_rule.unwrap_or(rule);
    if !rule.allowed_on(workers.os) {
        return Err(invalid("unload rule is unavailable on this host"));
    }
    let rule = workers.session_rule(rule);
    let gate = match kind {
        WorkerKind::Speech => &workers.speech_session,
        WorkerKind::Cleanup | WorkerKind::Models | WorkerKind::Sync => &workers.cleanup_session,
    };
    let _guard = take_gate(gate, GATE_WAIT)?;
    *lock(match kind {
        WorkerKind::Speech => &workers.speech_rule,
        WorkerKind::Cleanup | WorkerKind::Models | WorkerKind::Sync => &workers.cleanup_rule,
    }) = rule;
    workers.rule_changed();
    stream.allow_idle_wait()?;
    let (mut input, output) = stream.split()?;
    let output = Arc::new(Mutex::new(output));
    let jobs = Arc::new(Mutex::new(HashMap::<u64, u64>::new()));
    let cache = data.join("cache/remote");
    std::fs::create_dir_all(&cache)?;
    let mut audio = None;
    let mut live: Option<live::Input> = None;
    let result = (|| {
        loop {
            let frame = if live.is_some() {
                hushpen_core::protocol::read_frame_limited(&mut input, 64 * 1024)
            } else {
                read_frame(&mut input)
            };
            let Some(frame) = frame.map_err(io::Error::other)? else {
                break;
            };
            if frame.kind == FrameKind::Binary
                && let Some(active) = &mut live
            {
                active.append(&frame.payload)?;
                input.set_read_deadline(Some(active.deadline()));
                continue;
            }
            if frame.kind != FrameKind::Json {
                return Err(invalid("expected a worker control frame"));
            }
            if kind == WorkerKind::Speech {
                let value: Value =
                    serde_json::from_slice(&frame.payload).map_err(io::Error::other)?;
                if value["type"] == "remote_live_start" {
                    if audio.is_some() || live.is_some() || !lock(&jobs).is_empty() {
                        return Err(invalid("audio is already pending"));
                    }
                    let active = live::Input::start(&value, &cache, &workers, &output, &jobs)?;
                    input.set_read_deadline(Some(active.deadline()));
                    live = Some(active);
                    continue;
                }
                if value.get("type").and_then(Value::as_str) == Some("remote_audio") {
                    if audio.is_some() || live.is_some() || !lock(&jobs).is_empty() {
                        return Err(invalid("audio is already pending"));
                    }
                    audio = Some(receive_audio(&mut input, &cache, &value)?);
                    continue;
                }
                let request = Request::from_frame(&frame).map_err(io::Error::other)?;
                if matches!(request, Request::Shutdown) {
                    break;
                }
                if let Some(active) = &live {
                    match request {
                        Request::FinishLive { job } if job == active.job => {
                            if let Some(active) = live.take() {
                                active.finish(&workers)?;
                            }
                            input.set_read_deadline(None);
                            continue;
                        }
                        Request::Cancel { job } if job == active.job => {
                            live = None;
                            input.set_read_deadline(None);
                        }
                        Request::Ping => {}
                        _ => return Err(invalid("unexpected control during live audio")),
                    }
                }
                speech(request, &workers, &output, &jobs, data, rule, &mut audio)?;
            } else {
                let request = LlmRequest::from_frame(&frame).map_err(io::Error::other)?;
                if matches!(request, LlmRequest::Shutdown) {
                    break;
                }
                cleanup(request, &workers, &output, &jobs, data, rule)?;
            }
        }
        Ok(())
    })();
    for job in lock(&jobs).values() {
        match kind {
            WorkerKind::Speech => workers.speech.cancel(*job),
            WorkerKind::Cleanup | WorkerKind::Models | WorkerKind::Sync => {
                workers.cleanup.cancel(*job)
            }
        }
    }
    result
}

fn send(output: &Output, value: &Value) -> io::Result<()> {
    write_json(&mut *lock(output), value).map_err(io::Error::other)
}
pub(crate) fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn receive_audio(
    input: &mut RemoteReader,
    cache: &Path,
    value: &Value,
) -> io::Result<NamedTempFile> {
    let deadline = Instant::now() + Duration::from_secs(60);
    input.set_read_deadline(Some(deadline));
    let result = receive_audio_until(input, cache, value, deadline);
    input.set_read_deadline(None);
    result
}

fn receive_audio_until(
    input: &mut impl Read,
    cache: &Path,
    value: &Value,
    deadline: Instant,
) -> io::Result<NamedTempFile> {
    let mut left = value
        .get("bytes")
        .and_then(Value::as_u64)
        .filter(|bytes| *bytes > 0 && *bytes <= hushpen_core::dictation::PAIRED_WAV_BYTES)
        .ok_or_else(|| invalid("invalid remote audio length"))?;
    let mut file = tempfile::Builder::new().suffix(".wav").tempfile_in(cache)?;
    while left > 0 {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "audio transfer timed out",
            ));
        }
        let frame = read_frame(input)
            .map_err(io::Error::other)?
            .ok_or_else(|| invalid("incomplete remote audio"))?;
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "audio transfer timed out",
            ));
        }
        if frame.kind != FrameKind::Binary
            || frame.payload.is_empty()
            || frame.payload.len() > 64 * 1024
            || frame.payload.len() as u64 > left
        {
            return Err(invalid("invalid remote audio frame"));
        }
        file.write_all(&frame.payload)?;
        left -= frame.payload.len() as u64;
    }
    file.flush()?;
    Ok(file)
}

/// The client asks for its own core count; the host never runs more threads than it has cores.
fn worker_threads(threads: u32, cores: usize) -> io::Result<usize> {
    if !(1..=64).contains(&threads) {
        return Err(invalid("worker threads must be 1 to 64"));
    }
    Ok((threads as usize).min(cores.max(1)))
}

pub(crate) fn host_cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// The catalog pin of a requested model file and the host folder it belongs in.
pub(crate) fn pin(
    incoming: &str,
    kind: ModelKind,
) -> io::Result<(&'static str, &'static catalog::ModelFile)> {
    let filename = incoming
        .rsplit(['/', '\\'])
        .next()
        .ok_or_else(|| invalid("invalid model file"))?;
    let catalog = catalog::embedded();
    let (folder, entries) = match kind {
        ModelKind::Speech => ("models/whisper", &catalog.whisper),
        ModelKind::Cleanup => ("models/llm", &catalog.llm),
        ModelKind::SpeechExtra => return Err(invalid("the add-on is not served")),
        ModelKind::Voice | ModelKind::VoiceExtra => return Err(invalid("voice is not served")),
        ModelKind::Speakers => return Err(invalid("speaker labels are not served")),
    };
    let pin = entries
        .iter()
        .flat_map(|entry| &entry.files)
        .find(|file| file.file == filename)
        .ok_or_else(|| invalid("model is not in the host catalog"))?;
    Ok((folder, pin))
}

/// One download at a time, so two sessions never write the same partial file.
static FETCHING: Mutex<()> = Mutex::new(());

pub(crate) type Download<'a> =
    &'a dyn Fn(&hushpen_store::net::download::Spec) -> Result<(), String>;

/// A catalog model the host does not have yet is downloaded and verified first, then checked
/// like any other. A file that exists but fails verification is refused, never replaced.
pub(crate) fn fetch_model(
    data: &Path,
    incoming: &str,
    kind: ModelKind,
    download: Download,
) -> io::Result<PathBuf> {
    let (folder, pin) = pin(incoming, kind)?;
    let dest = data.join(folder).join(&pin.file);
    let partial = data
        .join("cache/downloads")
        .join(format!("{}.download", pin.file));
    if dest.exists() {
        let _one = lock(&FETCHING);
        stamp_whole_file(&dest, pin.bytes, &pin.sha256)?;
    } else {
        let _one = lock(&FETCHING);
        if !dest.exists() {
            let free = hushpen_store::model_files::free_bytes(data)?;
            if !hushpen_store::model_files::has_room(free, bytes_left(&partial, pin.bytes)) {
                return Err(io::Error::other(format!(
                    "the host has {} MB free, {} needs {} MB",
                    free >> 20,
                    pin.file,
                    pin.bytes >> 20
                )));
            }
            log::info!("MODEL_DOWNLOAD_START {} {} bytes", pin.file, pin.bytes);
            download(&hushpen_store::net::download::Spec {
                url: pin.url.clone(),
                bytes: pin.bytes,
                sha256: pin.sha256.clone(),
                partial,
                dest: dest.clone(),
            })
            .map_err(|detail| {
                log::warn!("MODEL_DOWNLOAD_FAILED {} {detail}", pin.file);
                io::Error::other(format!(
                    "the host could not download {}: {detail}",
                    pin.file
                ))
            })?;
        }
    }
    model_path(data, incoming, kind)
}

/// The bytes a download still writes: it goes on from the partial file of an earlier try.
fn bytes_left(partial: &Path, bytes: u64) -> u64 {
    bytes - std::fs::metadata(partial).map_or(0, |meta| meta.len().min(bytes))
}

/// A file without a valid stamp, such as one copied from another disk, is hashed once. Only the
/// pinned bytes get a stamp, so a damaged file is still refused.
fn stamp_whole_file(model: &Path, bytes: u64, sha256: &str) -> io::Result<()> {
    use hushpen_store::model_files::{Check, check, verify};
    if check(model, bytes, sha256) == Check::NeedsHash {
        verify(model, bytes, sha256, |_| true)?;
    }
    Ok(())
}

/// Deletes the recordings a killed host left behind. Call it before the first session.
pub fn clear_recordings(data: &Path) {
    let Ok(entries) = std::fs::read_dir(data.join("cache/remote")) else {
        return;
    };
    for entry in entries.flatten() {
        if let Err(problem) = std::fs::remove_file(entry.path()) {
            log::warn!("REMOTE_RECORDING_KEPT {problem}");
        }
    }
}

/// The real transfer: Hugging Face only, pinned size and sha256, `.verified` stamp on success.
pub(crate) fn download(spec: &hushpen_store::net::download::Spec) -> Result<(), String> {
    use hushpen_store::net::download::Downloader;
    use hushpen_store::net::fetch::UreqFetcher;
    use hushpen_store::net::policy::Policy;
    let policy = Policy::model_download();
    Downloader::new(policy, Box::new(UreqFetcher::new(&policy)))
        .run(
            spec,
            &std::sync::atomic::AtomicBool::new(false),
            &mut |_| {},
        )
        .map(|_| ())
        .map_err(|failure| failure.detail)
}

pub(crate) fn model_path(data: &Path, incoming: &str, kind: ModelKind) -> io::Result<PathBuf> {
    let (folder, pin) = pin(incoming, kind)?;
    let root = data.join(folder).canonicalize()?;
    let path = root.join(&pin.file).canonicalize()?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(invalid("model is outside the host model folder"));
    }
    if !hushpen_store::model_files::is_verified(&path)
        || hushpen_store::model_files::check(&path, pin.bytes, &pin.sha256)
            != hushpen_store::model_files::Check::Ready
    {
        return Err(invalid("model has not passed verification"));
    }
    Ok(path)
}

fn speech(
    request: Request,
    workers: &Arc<Workers>,
    output: &Output,
    jobs: &Arc<Mutex<HashMap<u64, u64>>>,
    data: &Path,
    rule: UnloadRule,
    audio: &mut Option<NamedTempFile>,
) -> io::Result<()> {
    match request {
        Request::Hello { protocol } => {
            if protocol != PROTOCOL_VERSION {
                return Err(invalid("speech protocol does not match"));
            }
            send(
                output,
                &Event::Ready {
                    version: env!("CARGO_PKG_VERSION").into(),
                    protocol: PROTOCOL_VERSION,
                    gpu: false,
                    remote_live: true,
                }
                .to_json(),
            )
        }
        Request::Ping => send(output, &Event::Pong.to_json()),
        Request::Unload => {
            *lock(&workers.wanted) = None;
            workers.speech.unload();
            Ok(())
        }
        Request::LoadModel {
            path, gpu, threads, ..
        } => {
            let threads = match worker_threads(threads, host_cores()) {
                Ok(threads) => threads,
                Err(problem) => {
                    return send(
                        output,
                        &Event::error(None, error::ENGINE_LOAD_FAILED, problem.to_string())
                            .to_json(),
                    );
                }
            };
            let file = match pin(&path, ModelKind::Speech) {
                Ok((_, pin)) => pin.file.clone(),
                Err(problem) => {
                    return send(
                        output,
                        &Event::error(None, error::ENGINE_LOAD_FAILED, problem.to_string())
                            .to_json(),
                    );
                }
            };
            if !workers.claim(Part::Speech) {
                return Err(invalid("speech worker is busy"));
            }
            let output = Arc::clone(output);
            let workers = Arc::clone(workers);
            let data = data.to_path_buf();
            // A missing model downloads on this thread, so the session keeps answering pings.
            std::thread::spawn(move || {
                // The owner's Run on and Threads win; the app's own choice is what gets saved.
                let (run_gpu, run_threads) = crate::models::options(&data, gpu, threads);
                let spec =
                    fetch_model(&data, &path, ModelKind::Speech, &download).map(|path| LoadSpec {
                        path,
                        gpu: run_gpu,
                        threads: run_threads,
                        idle: idle(rule),
                        keep: workers.keep.load(Ordering::Acquire),
                    });
                let load = spec.as_ref().map(|spec| {
                    workers
                        .speech
                        .load_model(spec.clone())
                        .wait_timeout(Duration::from_secs(120))
                });
                let event = match load {
                    Err(problem) => {
                        Event::error(None, error::ENGINE_LOAD_FAILED, problem.to_string())
                    }
                    Ok(Some(Ok(loaded))) => {
                        if let Ok(spec) = &spec {
                            let asked = LoadSpec {
                                gpu,
                                threads,
                                ..spec.clone()
                            };
                            crate::models::remember_speech(&data, &asked, &file);
                        }
                        *lock(&workers.wanted) = spec.ok();
                        Event::Loaded {
                            model: loaded.model,
                            ms: loaded.ms,
                            gpu: loaded.gpu,
                        }
                    }
                    Ok(Some(Err(failure))) => {
                        Event::error(None, error::ENGINE_LOAD_FAILED, failure.detail)
                    }
                    Ok(None) => Event::error(
                        None,
                        error::ENGINE_LOAD_FAILED,
                        "the host model load timed out",
                    ),
                };
                workers.release(Part::Speech);
                let _ = send(&output, &event.to_json());
            });
            Ok(())
        }
        Request::Cancel { job } => {
            if let Some(job) = lock(jobs).get(&job) {
                workers.speech.cancel(*job);
            }
            Ok(())
        }
        Request::Transcribe {
            job,
            language,
            prompt,
            ..
        } => {
            let audio = audio
                .take()
                .ok_or_else(|| invalid("speech requires transferred audio"))?;
            if !workers.claim(Part::Speech) {
                return Err(invalid("speech worker is busy"));
            }
            let stream = Arc::clone(output);
            let handle = workers.speech.transcribe_with_progress(
                TranscribeSpec {
                    wav_path: audio.path().into(),
                    language,
                    prompt,
                },
                Some(Arc::new(move |progress| {
                    let _ = send(
                        &stream,
                        &Event::Progress {
                            job,
                            fraction: progress.fraction.into(),
                            audio_ms: progress.audio_ms,
                        }
                        .to_json(),
                    );
                })),
            );
            lock(jobs).insert(job, handle.id());
            let workers = Arc::clone(workers);
            let output = Arc::clone(output);
            let jobs = Arc::clone(jobs);
            std::thread::spawn(move || {
                finish_speech(
                    handle
                        .wait_timeout(Duration::from_secs(300))
                        .unwrap_or_else(|| {
                            handle.cancel();
                            JobOutcome::Cancelled
                        }),
                    job,
                    &output,
                );
                drop(audio);
                lock(&jobs).remove(&job);
                workers.release(Part::Speech);
            });
            Ok(())
        }
        Request::ImportFile {
            job,
            language,
            prompt,
            translate,
            ..
        } => {
            let audio = audio
                .take()
                .ok_or_else(|| invalid("import requires transferred audio"))?;
            if audio.as_file().metadata()?.len() > 256 * 1024 * 1024 {
                return Err(invalid("invalid remote import length"));
            }
            if !workers.claim(Part::Speech) {
                return Err(invalid("speech worker is busy"));
            }
            let handle = workers.speech.import(
                ImportSpec {
                    path: audio.path().into(),
                    language,
                    prompt,
                    translate,
                },
                None,
            );
            lock(jobs).insert(job, handle.id());
            let workers = Arc::clone(workers);
            let output = Arc::clone(output);
            let jobs = Arc::clone(jobs);
            std::thread::spawn(move || {
                finish_speech(
                    handle
                        .wait_timeout(Duration::from_secs(300))
                        .unwrap_or_else(|| {
                            handle.cancel();
                            JobOutcome::Cancelled
                        }),
                    job,
                    &output,
                );
                drop(audio);
                lock(&jobs).remove(&job);
                workers.release(Part::Speech);
            });
            Ok(())
        }
        Request::StartLive { job, .. } | Request::FinishLive { job } => send(
            output,
            &Event::error(
                Some(job),
                error::ENGINE_PROTOCOL,
                "This connection has no matching live audio upload.",
            )
            .to_json(),
        ),
        Request::Shutdown => Ok(()),
    }
}

fn finish_speech(outcome: JobOutcome, job: u64, output: &Output) {
    let event = match outcome {
        JobOutcome::Done(done) => {
            for segment in &done.segments {
                let _ = send(
                    output,
                    &Event::Segment {
                        job,
                        segment: segment.clone(),
                    }
                    .to_json(),
                );
            }
            Event::Result {
                job,
                text: done.text,
                language: done.language,
                segments: done.segments,
                audio_ms: done.audio_ms,
                ms: done.decode_ms,
            }
        }
        JobOutcome::Cancelled => Event::Cancelled { job },
        JobOutcome::Failed(failure) => Event::error(Some(job), &failure.code, failure.detail),
    };
    let _ = send(output, &event.to_json());
}

fn cleanup(
    request: LlmRequest,
    workers: &Arc<Workers>,
    output: &Output,
    jobs: &Arc<Mutex<HashMap<u64, u64>>>,
    data: &Path,
    rule: UnloadRule,
) -> io::Result<()> {
    let (job, work) = match request {
        LlmRequest::Hello { protocol } => {
            if protocol != LLM_PROTOCOL_VERSION {
                return Err(invalid("cleanup protocol does not match"));
            }
            return send(
                output,
                &LlmEvent::Ready {
                    version: env!("CARGO_PKG_VERSION").into(),
                    protocol: LLM_PROTOCOL_VERSION,
                    backend: "host".into(),
                }
                .to_json(),
            );
        }
        LlmRequest::Ping => return send(output, &LlmEvent::Pong.to_json()),
        LlmRequest::Unload => {
            workers.cleanup.unload();
            return Ok(());
        }
        LlmRequest::Cancel { job } => {
            if let Some(job) = lock(jobs).get(&job) {
                workers.cleanup.cancel(*job);
            }
            return Ok(());
        }
        LlmRequest::LoadModel {
            path,
            family,
            gpu,
            threads,
            ..
        } => {
            let threads = match worker_threads(threads, host_cores()) {
                Ok(threads) => threads,
                Err(problem) => {
                    return send(
                        output,
                        &LlmEvent::error(None, error::LLM_LOAD_FAILED, problem.to_string())
                            .to_json(),
                    );
                }
            };
            if let Err(problem) = pin(&path, ModelKind::Cleanup) {
                return send(
                    output,
                    &LlmEvent::error(None, error::LLM_LOAD_FAILED, problem.to_string()).to_json(),
                );
            }
            if !workers.claim(Part::Cleanup) {
                return Err(invalid("cleanup worker is busy"));
            }
            let output = Arc::clone(output);
            let workers = Arc::clone(workers);
            let data = data.to_path_buf();
            // A missing model downloads on this thread, so the session keeps answering pings.
            std::thread::spawn(move || {
                let file = path.clone();
                let path = fetch_model(&data, &path, ModelKind::Cleanup, &download);
                let (gpu, threads) = crate::models::options(&data, gpu, threads);
                let handle = path.map(|path| {
                    workers.cleanup.load_model(LlmSpec {
                        path,
                        family,
                        gpu,
                        threads,
                        idle: idle(rule),
                    })
                });
                let event = match handle.map(|handle| handle.wait_timeout(Duration::from_secs(120)))
                {
                    Err(problem) => {
                        LlmEvent::error(None, error::LLM_LOAD_FAILED, problem.to_string())
                    }
                    Ok(Some(Ok(done))) => {
                        if let Ok((_, pin)) = pin(&file, ModelKind::Cleanup) {
                            crate::models::remember(&data, Part::Cleanup, &pin.file);
                        }
                        LlmEvent::Loaded {
                            model: done.model,
                            ms: done.ms,
                            gpu: done.gpu,
                            backend: done.backend,
                        }
                    }
                    Ok(Some(Err(failure))) => {
                        LlmEvent::error(None, error::LLM_LOAD_FAILED, failure.detail)
                    }
                    Ok(None) => LlmEvent::error(
                        None,
                        error::LLM_LOAD_FAILED,
                        "the host model load timed out",
                    ),
                };
                workers.release(Part::Cleanup);
                let _ = send(&output, &event.to_json());
            });
            return Ok(());
        }
        LlmRequest::Cleanup {
            job,
            system,
            user,
            max_tokens,
            limit_reply,
        } => (
            job,
            LlmWork::Cleanup {
                system,
                user,
                max_tokens,
                limit_reply,
            },
        ),
        LlmRequest::Command {
            job,
            instruction,
            selection,
            max_tokens,
        } => (
            job,
            LlmWork::Command {
                instruction,
                selection,
                max_tokens,
            },
        ),
        LlmRequest::Shutdown => return Ok(()),
    };
    if !workers.claim(Part::Cleanup) {
        return Err(invalid("cleanup worker is busy"));
    }
    let handle = workers.cleanup.run(work);
    lock(jobs).insert(job, handle.id());
    let workers = Arc::clone(workers);
    let output = Arc::clone(output);
    let jobs = Arc::clone(jobs);
    std::thread::spawn(move || {
        let event = match handle
            .wait_timeout(Duration::from_secs(600))
            .unwrap_or_else(|| {
                handle.cancel();
                LlmOutcome::Cancelled
            }) {
            LlmOutcome::Done(done) => LlmEvent::Result {
                job,
                text: done.text,
                stats: done.stats,
            },
            LlmOutcome::Cancelled => LlmEvent::Cancelled { job },
            LlmOutcome::Failed(failure) => {
                LlmEvent::error(Some(job), &failure.code, failure.detail)
            }
        };
        let _ = send(&output, &event.to_json());
        lock(&jobs).remove(&job);
        workers.release(Part::Cleanup);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::protocol::write_frame;
    #[test]
    fn expired_audio_transfers_leave_no_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let problem = receive_audio_until(
            &mut &b""[..],
            directory.path(),
            &serde_json::json!({"bytes":1}),
            Instant::now(),
        )
        .unwrap_err();
        assert_eq!(problem.kind(), io::ErrorKind::TimedOut);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn network_loads_keep_the_existing_worker_thread_limit() {
        for threads in [0, 65, u32::MAX] {
            assert!(worker_threads(threads, 64).is_err());
        }
        for threads in [1, 64] {
            assert_eq!(worker_threads(threads, 64).unwrap(), threads as usize);
        }
        assert_eq!(worker_threads(8, 4).unwrap(), 4);
        assert_eq!(worker_threads(2, 4).unwrap(), 2);
        assert_eq!(worker_threads(8, 0).unwrap(), 1);
    }

    /// The next cleanup session starts when the last one closes; a 20 ms sleep loop used to
    /// add up to 20 ms.
    #[test]
    fn a_closing_session_wakes_the_next_one_at_once() {
        let gate = Arc::new(Mutex::new(()));
        let held = Arc::clone(&gate);
        let (taken, ready) = std::sync::mpsc::channel();
        let closing = std::thread::spawn(move || {
            let guard = take_gate(&held, Duration::ZERO).unwrap();
            taken.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(60));
            drop(guard);
            Instant::now()
        });
        ready.recv().unwrap();
        let _next = take_gate(&gate, Duration::from_secs(2)).unwrap();
        let woke = Instant::now();
        let closed = closing.join().unwrap();
        let late = woke.saturating_duration_since(closed);
        assert!(
            late < Duration::from_millis(5),
            "woke {late:?} after the close"
        );
    }

    #[test]
    fn a_new_session_waits_for_the_closing_one_but_not_forever() {
        let gate = Arc::new(Mutex::new(()));
        let held = Arc::clone(&gate);
        let closing = std::thread::spawn(move || {
            let _guard = held.lock().unwrap();
            std::thread::sleep(Duration::from_millis(200));
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(take_gate(&gate, Duration::from_secs(2)).is_ok());
        closing.join().unwrap();
        let _busy = gate.lock().unwrap();
        let began = Instant::now();
        let refused = take_gate(&gate, Duration::from_millis(100)).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
        assert!(began.elapsed() >= Duration::from_millis(100));
    }
    #[test]
    fn audio_frames_are_bounded_and_incomplete_audio_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let mut bytes = Vec::new();
        write_frame(&mut bytes, FrameKind::Binary, b"RIFF").unwrap();
        let file = receive_audio_until(
            &mut &bytes[..],
            directory.path(),
            &serde_json::json!({"bytes":4}),
            Instant::now() + Duration::from_secs(60),
        )
        .unwrap();
        assert_eq!(std::fs::read(file.path()).unwrap(), b"RIFF");
        assert!(
            receive_audio_until(
                &mut &bytes[..],
                directory.path(),
                &serde_json::json!({"bytes":5}),
                Instant::now() + Duration::from_secs(60),
            )
            .is_err()
        );
        assert!(
            receive_audio_until(
                &mut &bytes[..],
                directory.path(),
                &serde_json::json!({"bytes":u64::MAX}),
                Instant::now() + Duration::from_secs(60),
            )
            .is_err()
        );
    }
    #[test]
    fn a_partial_file_counts_toward_the_space_a_download_needs() {
        let directory = tempfile::tempdir().unwrap();
        let partial = directory.path().join("a.download");
        assert_eq!(bytes_left(&partial, 100), 100);
        std::fs::write(&partial, [0; 60]).unwrap();
        assert_eq!(bytes_left(&partial, 100), 40);
        assert_eq!(bytes_left(&partial, 50), 0);
    }

    #[test]
    fn a_whole_file_without_a_stamp_gets_one_and_a_damaged_file_does_not() {
        use hushpen_store::model_files::{hash_file, is_verified};
        let directory = tempfile::tempdir().unwrap();
        let model = directory.path().join("a.bin");
        std::fs::write(&model, b"model").unwrap();
        let sha256 = hash_file(&model, |_| true).unwrap();
        std::fs::write(&model, b"wrong").unwrap();
        stamp_whole_file(&model, 5, &sha256).unwrap();
        assert!(!is_verified(&model));
        std::fs::write(&model, b"model").unwrap();
        stamp_whole_file(&model, 5, &sha256).unwrap();
        assert!(is_verified(&model));
    }

    #[test]
    fn recordings_of_a_killed_host_are_deleted_at_the_next_start() {
        let directory = tempfile::tempdir().unwrap();
        clear_recordings(directory.path());
        let cache = directory.path().join("cache/remote");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("left.wav"), b"RIFF").unwrap();
        clear_recordings(directory.path());
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
    }

    #[test]
    fn unknown_model_paths_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["/etc/passwd", "../secrets.json", "C:\\Windows\\system.ini"] {
            assert!(model_path(directory.path(), name, ModelKind::Speech).is_err());
        }
    }

    #[test]
    fn a_catalog_filename_without_a_valid_stamp_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("models/whisper");
        std::fs::create_dir_all(&folder).unwrap();
        let filename = &catalog::embedded().whisper[0].files[0].file;
        std::fs::write(folder.join(filename), b"damaged").unwrap();
        assert!(model_path(directory.path(), filename, ModelKind::Speech).is_err());
    }

    #[test]
    fn a_missing_catalog_model_is_downloaded_but_unknown_or_damaged_files_are_not() {
        let directory = tempfile::tempdir().unwrap();
        let file = &catalog::embedded().whisper[0].files[0];
        let asked = std::cell::RefCell::new(Vec::new());
        let fake = |spec: &hushpen_store::net::download::Spec| {
            asked.borrow_mut().push(spec.clone());
            Err("offline".to_owned())
        };
        let missing = fetch_model(directory.path(), &file.file, ModelKind::Speech, &fake);
        assert!(
            missing
                .unwrap_err()
                .to_string()
                .contains("could not download")
        );
        let spec = asked.borrow()[0].clone();
        assert_eq!(spec.url, file.url);
        assert_eq!(spec.sha256, file.sha256);
        assert_eq!(
            spec.dest,
            directory.path().join("models/whisper").join(&file.file)
        );

        for name in ["/etc/passwd", "../secrets.json"] {
            assert!(fetch_model(directory.path(), name, ModelKind::Speech, &fake).is_err());
        }
        std::fs::create_dir_all(directory.path().join("models/whisper")).unwrap();
        std::fs::write(&spec.dest, b"damaged").unwrap();
        assert!(fetch_model(directory.path(), &file.file, ModelKind::Speech, &fake).is_err());
        assert_eq!(asked.borrow().len(), 1);
    }
}
