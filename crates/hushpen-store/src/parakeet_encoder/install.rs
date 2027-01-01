use super::{BUNDLE, Check, ModelFile, Path, PathBuf, catalog, complete, model_files};
use crate::data_dir::DataDir;
use crate::net::download::{Downloader, Failure, Outcome, Progress, Spec};
use crate::net::fetch::UreqFetcher;
use crate::net::policy::Policy;
use hushpen_core::error::{DOWNLOAD_FAILED, MODEL_HASH_MISMATCH};
use std::fs;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Missing,
    Incomplete,
    Downloading,
    Ready,
}

const STAGE: &str = "parakeet_v3/encoder_staging";

// The desktop has one model manager. Serialize publish, cancellation and
// deletion, without holding the lock during the network or hash work.
struct Job {
    folder: PathBuf,
    cancel: AtomicBool,
    remove: AtomicBool,
}
static ACTIVE: Mutex<Option<Arc<Job>>> = Mutex::new(None);

fn active() -> std::sync::MutexGuard<'static, Option<Arc<Job>>> {
    ACTIVE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn state(data: &DataDir) -> State {
    let root = data.whisper_models_dir();
    if active().as_ref().is_some_and(|job| job.folder == root) {
        return State::Downloading;
    }
    let bundle = root.join(BUNDLE);
    if complete(&bundle, catalog::parakeet_encoder()) {
        State::Ready
    } else if bundle.exists() || root.join(STAGE).exists() {
        State::Incomplete
    } else {
        State::Missing
    }
}

pub fn cancel(data: &DataDir) {
    if let Some(job) = active()
        .as_ref()
        .filter(|j| j.folder == data.whisper_models_dir())
    {
        job.cancel.store(true, Ordering::Release);
    }
}

fn remove_dir(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn partial(data: &DataDir, file: &ModelFile) -> PathBuf {
    data.downloads_dir()
        .join(format!("parakeet_encoder.{}.download", file.sha256))
}

fn discard(data: &DataDir) -> io::Result<()> {
    remove_dir(&data.whisper_models_dir().join(STAGE))?;
    for file in catalog::parakeet_encoder() {
        model_files::remove(&partial(data, file))?;
    }
    Ok(())
}

/// Also called when deleting the parent. A worker that finishes late cannot
/// publish after this call and removes any partial file it still has open.
pub fn delete(data: &DataDir) -> io::Result<()> {
    let root = data.whisper_models_dir();
    let guard = active();
    if let Some(job) = guard.as_ref().filter(|j| j.folder == root) {
        job.remove.store(true, Ordering::Release);
        job.cancel.store(true, Ordering::Release);
    } else {
        discard(data)?;
    }
    remove_dir(&root.join(BUNDLE))
}

fn failed(detail: impl ToString) -> Failure {
    Failure {
        code: DOWNLOAD_FAILED,
        detail: detail.to_string(),
    }
}

/// Blocking, like Downloader::run. Call only from an explicit download action
/// on a background worker. Progress counts the whole bundle, including resumes.
pub fn start(data: &DataDir, progress: &mut dyn FnMut(Progress)) -> Result<Outcome, Failure> {
    let policy = Policy::model_download();
    let downloader = Downloader::new(policy, Box::new(UreqFetcher::new(&policy)));
    let parent = &catalog::embedded()
        .whisper(catalog::SPEECH_DEFAULT)
        .expect("Parakeet")
        .files[0];
    run(
        data,
        parent,
        catalog::parakeet_encoder(),
        &downloader,
        progress,
    )
}

fn run(
    data: &DataDir,
    parent: &ModelFile,
    pins: &[ModelFile],
    downloader: &Downloader,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, Failure> {
    let root = data.whisper_models_dir();
    let bundle = root.join(BUNDLE);
    let stage = root.join(STAGE);
    let job = Arc::new(Job {
        folder: root.clone(),
        cancel: AtomicBool::new(false),
        remove: AtomicBool::new(false),
    });
    {
        let mut guard = active();
        if guard.is_some() {
            return Err(failed("An encoder download is already running."));
        }
        if !complete(&root, std::slice::from_ref(parent)) {
            return Err(failed("Install Hushpen P first."));
        }
        if complete(&bundle, pins) {
            return Ok(Outcome::Done);
        }
        *guard = Some(job.clone());
    }
    let result = (|| {
        fs::create_dir_all(&stage).map_err(failed)?;
        let total = pins.iter().map(|f| f.bytes).sum();
        let mut before = 0;
        for file in pins {
            if job.cancel.load(Ordering::Acquire) {
                return Ok(Outcome::Cancelled);
            }
            let dest = stage.join(&file.file);
            if model_files::check(&dest, file.bytes, &file.sha256) != Check::Ready {
                let spec = Spec {
                    url: file.url.clone(),
                    bytes: file.bytes,
                    sha256: file.sha256.clone(),
                    partial: partial(data, file),
                    dest,
                };
                if downloader.run_retaining_partial_on_cancel(&spec, &job.cancel, &mut |event| {
                    if let Progress::Bytes { done, .. } = event {
                        progress(Progress::Bytes {
                            done: before + done,
                            total,
                        });
                    }
                })? == Outcome::Cancelled
                {
                    return Ok(Outcome::Cancelled);
                }
            }
            before += file.bytes;
            progress(Progress::Bytes {
                done: before,
                total,
            });
        }
        progress(Progress::Verifying);
        if !complete(&stage, pins) {
            return Err(Failure {
                code: MODEL_HASH_MISMATCH,
                detail: "Incomplete encoder folder.".into(),
            });
        }
        Ok(Outcome::Done)
    })();
    let mut guard = active();
    *guard = None;
    if job.remove.load(Ordering::Acquire) {
        discard(data).map_err(failed)?;
    }
    if job.cancel.load(Ordering::Acquire) || !complete(&root, std::slice::from_ref(parent)) {
        return Ok(Outcome::Cancelled);
    }
    if result? == Outcome::Cancelled {
        return Ok(Outcome::Cancelled);
    }
    // An existing folder here failed the completeness check. No usable
    // installation is removed while the replacement is downloading.
    remove_dir(&bundle).map_err(failed)?;
    fs::rename(stage, bundle).map_err(failed)?;
    Ok(Outcome::Done)
}

#[cfg(test)]
mod tests;
