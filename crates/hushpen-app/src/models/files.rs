//! Where each model's files live, the start-up check of those files, and the download of a
//! model that has several.

use super::{ModelEvent, ModelState, Models, Transfer, failure_text};
use crate::net::download::{Failure, Outcome, Progress, Spec};
use hushpen_core::catalog::{ModelEntry, ModelFile, ModelKind};
use hushpen_core::error::{DOWNLOAD_FAILED, MODEL_HASH_MISMATCH, MODEL_OPEN_FAILED};
use hushpen_core::kokoro;
use hushpen_core::models::scan_state;
use hushpen_store::data_dir::DataDir;
use hushpen_store::model_files::{self, Check, Verdict};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The folder that holds the files of `entry`.
pub(super) fn folder(data: &DataDir, entry: &ModelEntry) -> PathBuf {
    match entry.kind {
        ModelKind::Speech => data.whisper_models_dir(),
        ModelKind::SpeechExtra => data
            .whisper_models_dir()
            .join(hushpen_store::parakeet_encoder::BUNDLE),
        ModelKind::Cleanup => data.llm_models_dir(),
        ModelKind::Voice | ModelKind::VoiceExtra => {
            data.tts_models_dir().join(entry.voice_folder())
        }
        ModelKind::Speakers => data.speaker_models_dir(),
    }
}

/// Each file of `entry` with its place on disk.
pub(super) fn paths<'a>(
    data: &DataDir,
    entry: &'a ModelEntry,
) -> impl Iterator<Item = (&'a ModelFile, PathBuf)> {
    let folder = folder(data, entry);
    entry.files.iter().map(move |file| {
        let path = folder.join(&file.file);
        (file, path)
    })
}

/// Whether the file at `path` is an earlier pin of `file`: the size of a pin it replaces, and a
/// stamp, when there is one, that holds that pin's hash. The content is not hashed here, so a
/// damaged file of the same size also counts; the update replaces it with the pinned file.
fn is_old_copy(path: &Path, file: &ModelFile) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Some(pin) = file.old_pin_of_size(meta.len()) else {
        return false;
    };
    model_files::read_stamp(path).is_none_or(|stamp| stamp.hash == pin.sha256)
}

/// Whether the model in `folder` is an update: a file is an earlier pin of its current file, and
/// every other file is there, to be hashed, or missing. A file that is neither is damaged.
pub(crate) fn is_update(folder: &Path, entry: &ModelEntry) -> bool {
    let mut old = false;
    for file in &entry.files {
        let path = folder.join(&file.file);
        if is_old_copy(&path, file) {
            old = true;
        } else if model_files::check(&path, file.bytes, &file.sha256) == Check::WrongSize {
            return false;
        }
    }
    old
}

/// A download for each file of `entry` that is not already on disk and stamped.
pub(super) fn missing_specs(data: &DataDir, entry: &ModelEntry) -> Vec<Spec> {
    paths(data, entry)
        .filter(|(file, path)| model_files::check(path, file.bytes, &file.sha256) != Check::Ready)
        .map(|(file, path)| Spec {
            url: file.url.clone(),
            bytes: file.bytes,
            sha256: file.sha256.clone(),
            partial: data.downloads_dir().join(partial_name(entry, file)),
            dest: path,
        })
        .collect()
}

/// Never resume a prefix from another revision, even when the catalog reuses the URL
/// and filename. Keep the extension so the normal sweep collects abandoned revisions.
fn partial_name(entry: &ModelEntry, file: &ModelFile) -> String {
    format!(
        "{}.{}.{}.download",
        entry.id,
        file.file.replace('/', "."),
        file.sha256
    )
}

#[test]
fn a_new_pin_cannot_resume_a_different_prefix() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::open(root.path()).unwrap();
    let mut entry = hushpen_core::catalog::embedded()
        .voice(hushpen_core::kokoro::MODEL_ID)
        .unwrap()
        .clone();
    let old = missing_specs(&data, &entry);
    std::fs::create_dir_all(data.downloads_dir()).unwrap();
    std::fs::write(&old[0].partial, b"first").unwrap();
    assert_eq!(
        bytes_to_fetch(&missing_specs(&data, &entry)),
        entry.bytes() - 5
    );
    entry.files[0].sha256 = "0".repeat(64);
    let new = missing_specs(&data, &entry);
    assert!(!new[0].partial.exists());
    assert_eq!(bytes_to_fetch(&new), entry.bytes());
    assert_eq!(new[1].partial, old[1].partial);
}

/// The bytes still to come: each file, less what its partial already holds.
pub(super) fn bytes_to_fetch(specs: &[Spec]) -> u64 {
    specs
        .iter()
        .map(|spec| {
            let held = std::fs::metadata(&spec.partial).map_or(0, |meta| meta.len());
            spec.bytes.checked_sub(held).unwrap_or(spec.bytes)
        })
        .fold(0, u64::saturating_add)
}

/// The old weights and runtime stay on disk until the new ones work. Neither can
/// be counted as free space. The worker appends less than one page of metadata.
pub(super) fn required_space(entry: &ModelEntry, specs: &[Spec]) -> u64 {
    let download = bytes_to_fetch(specs);
    if entry.id != kokoro::MODEL_ID {
        return download;
    }
    let weights = entry
        .files
        .iter()
        .find(|file| file.file == kokoro::MODEL_FILE);
    download.saturating_add(weights.map_or(0, |file| file.bytes.saturating_add(4096)))
}

const REJECTED: &str = "rejected_pin";

fn replacement(entry: &ModelEntry) -> Option<&ModelFile> {
    entry.files.iter().find(|file| !file.replaces.is_empty())
}

/// A bad revision must not start the same automatic migration on every launch.
/// A manual retry or a different catalog pin can still replace it.
pub(crate) fn reject(folder: &Path, entry: &ModelEntry) {
    if let Some(file) = replacement(entry)
        && let Err(error) =
            hushpen_store::atomic::write(&folder.join(REJECTED), file.sha256.as_bytes())
    {
        log::warn!("MODELS_UPDATE cannot remember rejected pin: {error}");
    }
}

fn rejected(folder: &Path, entry: &ModelEntry) -> bool {
    replacement(entry).is_some_and(|file| {
        fs::read_to_string(folder.join(REJECTED)).is_ok_and(|hash| hash == file.sha256)
    })
}

/// Whether every file of a model is installed, also while an update of it waits.
pub(crate) fn ready(data: &DataDir, entry: &ModelEntry) -> bool {
    let folder = folder(data, entry);
    entry.files.iter().all(|file| {
        model_files::check(&folder.join(&file.file), file.bytes, &file.sha256) == Check::Ready
    }) || fallback_ready(&folder, entry)
}

/// Size alone only identifies a possible update. Read aloud also needs a valid
/// stamp for a catalogued previous revision and every unchanged companion file.
pub(crate) fn fallback_ready(folder: &Path, entry: &ModelEntry) -> bool {
    rejected(folder, entry)
        && entry.files.iter().all(|file| {
            let path = folder.join(&file.file);
            model_files::check(&path, file.bytes, &file.sha256) == Check::Ready
                || file
                    .replaces
                    .iter()
                    .any(|pin| model_files::check(&path, pin.bytes, &pin.sha256) == Check::Ready)
        })
}

/// Updates go into a private directory until the main thread accepts the job.
/// A late success after cancel therefore cannot overwrite a working model.
pub(super) struct Download {
    pub cancel: AtomicBool,
    specs: Vec<Spec>,
    pub folder: PathBuf,
    stage: Option<tempfile::TempDir>,
}

impl Download {
    pub fn new(folder: PathBuf, specs: Vec<Spec>, updating: bool) -> std::io::Result<Self> {
        let stage = updating
            .then(|| tempfile::tempdir_in(&folder))
            .transpose()?;
        Ok(Self {
            cancel: AtomicBool::new(false),
            specs,
            folder,
            stage,
        })
    }

    pub fn updating(&self) -> bool {
        self.stage.is_some()
    }

    fn staged(&self, dir: &Path, dest: &Path) -> PathBuf {
        dir.join(
            dest.strip_prefix(&self.folder)
                .expect("model file in its folder"),
        )
    }

    pub fn run(
        &self,
        entry: &ModelEntry,
        transfer: &Transfer,
        report: &mut dyn FnMut(Progress),
        load: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<Outcome, Failure> {
        let Some(stage) = &self.stage else {
            return run_download(&self.specs, transfer, &self.cancel, report);
        };
        let mut staged = self.specs.clone();
        for spec in &mut staged {
            spec.dest = self.staged(stage.path(), &spec.dest);
        }
        // An old file with no stamp must earn one before it can serve as fallback.
        for file in &entry.files {
            let path = self.folder.join(&file.file);
            if let Ok(meta) = fs::metadata(&path)
                && let Some(pin) = file.old_pin_of_size(meta.len())
                && model_files::check(&path, pin.bytes, &pin.sha256) == Check::NeedsHash
            {
                let _ = model_files::verify(&path, pin.bytes, &pin.sha256, |_| {
                    !self.cancel.load(Ordering::Relaxed)
                });
            }
        }
        if run_download(&staged, transfer, &self.cancel, report)? == Outcome::Cancelled
            || self.cancel.load(Ordering::Relaxed)
        {
            return Ok(Outcome::Cancelled);
        }
        for file in &entry.files {
            let path = stage.path().join(&file.file);
            if !path.exists() {
                let installed = self.folder.join(&file.file);
                if model_files::check(&installed, file.bytes, &file.sha256) == Check::Ready {
                    fs::hard_link(installed, path).map_err(install_error)?;
                    continue;
                }
            }
            if model_files::check(&path, file.bytes, &file.sha256) != Check::Ready {
                return Err(install_error(std::io::Error::other(
                    "missing verified model file",
                )));
            }
        }
        if entry.id == kokoro::MODEL_ID {
            // A long transfer can race other writers on the volume.
            let free = model_files::free_bytes(stage.path()).map_err(install_error)?;
            if !model_files::has_room(free, required_space(entry, &[])) {
                return Err(install_error(std::io::Error::other(
                    "insufficient space for the Kokoro runtime copy",
                )));
            }
            load(stage.path()).map_err(|detail| Failure {
                code: MODEL_OPEN_FAILED,
                detail,
            })?;
        }
        Ok(Outcome::Done)
    }

    pub fn install(&self) -> Result<(), Failure> {
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        // Keep the old files and stamps until every rename succeeds.
        let mut installed = Vec::new();
        for spec in &self.specs {
            let src = self.staged(stage.path(), &spec.dest);
            for (from, to) in [
                (
                    model_files::stamp_path(&src),
                    model_files::stamp_path(&spec.dest),
                ),
                (src, spec.dest.clone()),
            ] {
                let backup = stage.path().join(format!("previous_{}", installed.len()));
                let saved = to.exists().then_some(backup);
                let result = (|| {
                    if let Some(old) = &saved {
                        fs::hard_link(&to, old)?;
                    }
                    fs::rename(from, &to)
                })();
                if let Err(error) = result {
                    for (path, old) in installed.into_iter().rev() {
                        let rollback = match old {
                            Some(old) => fs::rename(old, path),
                            None => fs::remove_file(path),
                        };
                        if let Err(problem) = rollback {
                            log::error!("MODELS_UPDATE rollback failed: {problem}");
                        }
                    }
                    return Err(install_error(error));
                }
                installed.push((to, saved));
            }
        }
        let runtime = stage.path().join(kokoro::RUN_MODEL_FILE);
        if runtime.is_file() {
            // Optional cache. The worker can always regenerate it from the installed pin.
            let _ = fs::rename(runtime, self.folder.join(kokoro::RUN_MODEL_FILE));
        }
        let _ = fs::remove_file(self.folder.join(REJECTED));
        Ok(())
    }

    pub fn discard(&self) {
        if self.stage.is_none() {
            for spec in &self.specs {
                let _ = model_files::remove(&spec.dest);
            }
        }
    }
}

fn install_error(error: std::io::Error) -> Failure {
    Failure {
        code: MODEL_OPEN_FAILED,
        detail: error.to_string(),
    }
}

/// Fetches `specs` one after the other and reports them as one download. Only the last file's
/// hash check shows as checking, so a folder of files does not flicker between the two.
pub(super) fn run_download(
    specs: &[Spec],
    transfer: &Transfer,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
) -> Result<Outcome, Failure> {
    let total = specs.iter().map(|spec| spec.bytes).sum();
    let mut before = 0;
    for (index, spec) in specs.iter().enumerate() {
        let last = index + 1 == specs.len();
        let mut step = |progress| {
            report(match progress {
                Progress::Bytes { done, .. } => Progress::Bytes {
                    done: before + done,
                    total,
                },
                Progress::Verifying if !last => Progress::Bytes {
                    done: before + spec.bytes,
                    total,
                },
                Progress::Verifying => Progress::Verifying,
            });
        };
        if transfer(spec, cancel, &mut step)? == Outcome::Cancelled {
            return Ok(Outcome::Cancelled);
        }
        before += spec.bytes;
    }
    Ok(Outcome::Done)
}

/// Deletes every file of `entry` with its stamp, then a voice model's emptied folder.
pub(super) fn remove(data: &DataDir, entry: &ModelEntry) -> std::io::Result<()> {
    if entry.kind == ModelKind::SpeechExtra {
        return hushpen_store::parakeet_encoder::delete(data);
    }
    if entry.kind == ModelKind::VoiceExtra {
        let names = entry.files.iter().map(|file| file.file.as_str());
        return model_files::remove_all(&folder(data, entry), names);
    }
    for (_, path) in paths(data, entry) {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if entry.id == hushpen_core::catalog::SPEECH_NANO {
            hushpen_store::nano_cache::remove(data.root(), &path)?;
            continue;
        }
        model_files::remove(&path)?;
    }
    if entry.id == hushpen_core::catalog::SPEECH_DEFAULT {
        hushpen_store::parakeet_encoder::delete(data)?;
    }
    if entry.id == hushpen_core::neutts::MODEL_ID {
        // What the worker wrote beside the model goes with it. The extras have gone before.
        for name in hushpen_core::neutts::WORKER_FOLDERS {
            match std::fs::remove_dir_all(folder(data, entry).join(name)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
    }
    if entry.kind == ModelKind::Voice {
        let _ = fs::remove_file(folder(data, entry).join(REJECTED));
        // The worker's loadable copy of the weights goes with them.
        model_files::remove(&folder(data, entry).join(hushpen_core::kokoro::RUN_MODEL_FILE))?;
        // Only an empty folder goes; anything the user put there stays.
        let _ = std::fs::remove_dir(folder(data, entry));
    }
    Ok(())
}

impl Models {
    /// Reads every model's state. A model whose files all have stamps that still match is ready
    /// at once; one with an unstamped file is hashed on a worker thread and stays `Verifying`
    /// until the hashes are known. Returns the models whose files are an earlier pin: they are
    /// not failed, and the caller updates them.
    pub(super) fn scan(&mut self) -> Vec<String> {
        let mut to_hash = Vec::new();
        let mut failed = Vec::new();
        let mut stale = Vec::new();
        for row in &mut self.rows {
            if matches!(row.state, ModelState::Downloading { .. }) {
                continue;
            }
            let dir = folder(&self.storage.data, &row.entry);
            if is_update(&dir, &row.entry) {
                row.state = scan_state(true, false, false, false);
                if !rejected(&dir, &row.entry) {
                    stale.push(row.entry.id.clone());
                }
                continue;
            }
            let checks: Vec<_> = paths(&self.storage.data, &row.entry)
                .map(|(file, path)| {
                    let check = model_files::check(&path, file.bytes, &file.sha256);
                    (check, (path, file.bytes, file.sha256.clone()))
                })
                .collect();
            let any = |wanted: Check| checks.iter().any(|(check, _)| *check == wanted);
            row.state = scan_state(
                false,
                any(Check::WrongSize),
                any(Check::Missing),
                any(Check::NeedsHash),
            );
            match row.state {
                ModelState::Failed => failed.push(failure_text(&row.entry)),
                ModelState::Verifying => {
                    let files = checks
                        .into_iter()
                        .filter(|(check, _)| *check == Check::NeedsHash)
                        .map(|(_, file)| file)
                        .collect::<Vec<_>>();
                    to_hash.push((row.entry.id.clone(), files));
                }
                _ => {}
            }
        }
        if let Some(message) = failed.pop() {
            self.set_notice(MODEL_HASH_MISMATCH, message);
        }
        if to_hash.is_empty() {
            return stale;
        }
        let events = self.events.clone();
        let spawned = (self.spawn)(Box::new(move || {
            for (id, files) in to_hash {
                let ready = files.iter().all(|(path, bytes, sha256)| {
                    matches!(
                        model_files::verify(path, *bytes, sha256, |_| true),
                        Ok(Verdict::Ready { .. })
                    )
                });
                if !ready {
                    log::warn!("{MODEL_HASH_MISMATCH} model={id} failed the hash check");
                }
                let _ = events.unbounded_send(ModelEvent::Verified { id, ready });
            }
        }));
        if let Err(error) = spawned {
            log::warn!("{DOWNLOAD_FAILED} could not start the hash check: {error}");
            for row in &mut self.rows {
                if row.state == ModelState::Verifying {
                    row.state = ModelState::Failed;
                }
            }
        }
        stale
    }
}
