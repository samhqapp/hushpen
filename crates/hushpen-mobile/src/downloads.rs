//! Downloads the pinned files of a model that lies in a folder of its own, one download at a time.

use crate::{DownloadProgress, MobileError};
use hushpen_core::catalog::ModelFile;
use hushpen_store::model_files::{self, Check};
use hushpen_store::net::{download, fetch::UreqFetcher, policy::Policy};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct Downloads {
    busy: AtomicBool,
    cancel: AtomicBool,
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) fn ready(dir: &Path, files: &[ModelFile]) -> bool {
    files.iter().all(|file| {
        model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) == Check::Ready
    })
}

/// The bytes a download still writes: it goes on from the partial file of an earlier try.
pub(crate) fn bytes_left(partial: &Path, bytes: u64) -> u64 {
    bytes - std::fs::metadata(partial).map_or(0, |meta| meta.len().min(bytes))
}

impl Downloads {
    pub(crate) fn running(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    /// Fetches what is missing of `files` into `dir`. False when the person stopped it.
    pub(crate) fn run(
        &self,
        data: &Path,
        id: &str,
        dir: &Path,
        files: &[ModelFile],
        progress: Option<&dyn DownloadProgress>,
    ) -> Result<bool, MobileError> {
        self.run_with(data, id, dir, files, None, progress)
    }

    /// [`Downloads::run`] with the person's Hugging Face token, for a gated model.
    pub(crate) fn run_with(
        &self,
        data: &Path,
        id: &str,
        dir: &Path,
        files: &[ModelFile],
        token: Option<&str>,
        progress: Option<&dyn DownloadProgress>,
    ) -> Result<bool, MobileError> {
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(MobileError::failed("this download is already running"));
        }
        let _busy = Busy(&self.busy);
        self.cancel.store(false, Ordering::Release);
        let partials = data.join("cache/downloads");
        std::fs::create_dir_all(dir).map_err(MobileError::failed)?;
        std::fs::create_dir_all(&partials).map_err(MobileError::failed)?;
        let total: u64 = files.iter().map(|file| file.bytes).sum();
        let missing: Vec<_> = files
            .iter()
            .filter(|file| {
                model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) != Check::Ready
            })
            .collect();
        let needed: u64 = missing.iter().map(|file| file.bytes).sum();
        let partial = |file: &ModelFile| {
            partials.join(format!("{id}-{}.download", file.file.replace('/', "_")))
        };
        let left: u64 = missing
            .iter()
            .map(|file| bytes_left(&partial(file), file.bytes))
            .sum();
        let free = model_files::free_bytes(data).map_err(MobileError::failed)?;
        if !model_files::has_room(free, left) {
            return Err(MobileError::coded(hushpen_core::error::MODEL_NO_SPACE, ""));
        }
        let mut before = total - needed;
        let policy = Policy::model_download();
        for file in missing {
            let fetcher = UreqFetcher::with_token(&policy, token.map(str::to_owned));
            let downloader = download::Downloader::new(policy, Box::new(fetcher));
            let outcome = downloader
                .run(
                    &download::Spec {
                        url: file.url.clone(),
                        bytes: file.bytes,
                        sha256: file.sha256.clone(),
                        partial: partial(file),
                        dest: dir.join(&file.file),
                    },
                    &self.cancel,
                    &mut |event| {
                        if let Some(progress) = progress {
                            match event {
                                download::Progress::Bytes { done, .. } => {
                                    progress.bytes(before + done, total);
                                }
                                download::Progress::Verifying => progress.verifying(),
                            }
                        }
                    },
                )
                .map_err(|failure| MobileError::coded(failure.code, &failure.detail))?;
            if outcome != download::Outcome::Done {
                return Ok(false);
            }
            before += file.bytes;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_file_counts_toward_the_space_a_download_needs() {
        let folder = tempfile::tempdir().unwrap();
        let partial = folder.path().join("a.download");
        assert_eq!(bytes_left(&partial, 100), 100);
        std::fs::write(&partial, [0; 60]).unwrap();
        assert_eq!(bytes_left(&partial, 100), 40);
        assert_eq!(bytes_left(&partial, 50), 0);
    }
}
