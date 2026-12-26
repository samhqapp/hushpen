//! Downloads the pinned files of a model that lies in a folder of its own, one download at a time.

use crate::{DownloadProgress, MobileError};
use hushpen_core::catalog::ModelFile;
use hushpen_store::model_files::{self, Check};
use hushpen_store::net::{download, fetch::UreqFetcher, policy::Policy};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct Downloads {
    busy: AtomicBool,
    cancel: AtomicBool,
    generation: Mutex<u64>,
}

pub(crate) struct Busy<'a>(&'a Downloads);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

fn partial(dir: &Path, id: &str, file: &ModelFile) -> PathBuf {
    dir.join(format!("{id}-{}.download", file.file.replace('/', "_")))
}

fn remaining(path: &Path, bytes: u64) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= bytes => bytes - meta.len(),
        _ => bytes,
    }
}

pub(crate) fn ready(dir: &Path, files: &[ModelFile]) -> bool {
    files.iter().all(|file| {
        model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) == Check::Ready
    })
}

impl Downloads {
    pub(crate) fn running(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub(crate) fn cancel(&self) {
        let mut generation = crate::lock(&self.generation);
        *generation = generation.wrapping_add(1);
        self.cancel.store(true, Ordering::Release);
    }

    pub(crate) fn generation(&self) -> u64 {
        *crate::lock(&self.generation)
    }

    // Serialize the reset with cancellation, including cancellation before worker entry.
    pub(crate) fn begin(&self, expected: u64) -> Result<Option<Busy<'_>>, MobileError> {
        let generation = crate::lock(&self.generation);
        if *generation != expected {
            return Ok(None);
        }
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(MobileError::failed("this download is already running"));
        }
        self.cancel.store(false, Ordering::Release);
        Ok(Some(Busy(self)))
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
        let Some(job) = self.begin(self.generation())? else {
            return Ok(false);
        };
        job.run_with(data, id, dir, files, None, progress)
    }
}

impl Busy<'_> {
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
        let partials = data.join("cache/downloads");
        std::fs::create_dir_all(dir).map_err(MobileError::failed)?;
        std::fs::create_dir_all(&partials).map_err(MobileError::failed)?;
        let total: u64 = files.iter().map(|file| file.bytes).sum();
        let missing: Vec<_> = files
            .iter()
            .filter(|file| {
                model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) != Check::Ready
            })
            .map(|file| (file, partial(&partials, id, file)))
            .collect();
        let needed: u64 = missing
            .iter()
            .map(|(file, path)| remaining(path, file.bytes))
            .sum();
        let free = model_files::free_bytes(data).map_err(MobileError::failed)?;
        if !model_files::has_room(free, needed) {
            return Err(MobileError::coded(hushpen_core::error::MODEL_NO_SPACE, ""));
        }
        // The downloader includes the resumed prefix in its own byte count.
        let mut before = total - missing.iter().map(|(file, _)| file.bytes).sum::<u64>();
        let policy = Policy::model_download();
        for (file, partial) in missing {
            if self.0.cancel.load(Ordering::Acquire) {
                return Ok(false);
            }
            let fetcher = UreqFetcher::with_token(&policy, token.map(str::to_owned));
            let downloader = download::Downloader::new(policy, Box::new(fetcher));
            let outcome = downloader
                .run(
                    &download::Spec {
                        url: file.url.clone(),
                        bytes: file.bytes,
                        sha256: file.sha256.clone(),
                        partial,
                        dest: dir.join(&file.file),
                    },
                    &self.0.cancel,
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
    fn only_resumable_bytes_reduce_disk_demand() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("part");
        assert_eq!(remaining(&path, 1000), 1000);
        for (len, needed) in [(900, 100), (1001, 1000), (1000, 0)] {
            std::fs::write(&path, vec![0; len]).unwrap();
            assert_eq!(remaining(&path, 1000), needed);
        }
    }

    #[test]
    fn mixed_bundle_still_verifies_a_complete_partial() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("model");
        let cache = tmp.path().join("cache/downloads");
        std::fs::create_dir_all(&cache).unwrap();
        let files = ["one", "sub/two"].map(|name| ModelFile {
            file: name.into(),
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            url: "https://huggingface.co/test".into(),
            replaces: vec![],
        });
        let downloads = Downloads::default();
        let run = || downloads.run(tmp.path(), "voice", &dir, &files, None);
        std::fs::write(cache.join("voice-one.download"), b"abc").unwrap();
        let second = cache.join("voice-sub_two.download");
        std::fs::write(&second, b"bad").unwrap();
        assert!(run().is_err());
        assert!(dir.join("one").exists());
        assert!(!dir.join("sub/two").exists());
        std::fs::write(second, b"abc").unwrap();
        assert!(run().unwrap());
        assert!(ready(&dir, &files));
    }

    #[test]
    fn cancellation_survives_worker_start_and_the_gap_between_files() {
        let downloads = Downloads::default();
        let batch = downloads.generation();
        downloads.cancel();
        assert!(downloads.begin(batch).unwrap().is_none());
        let retry = downloads.generation();
        let job = downloads.begin(retry).unwrap().unwrap();
        assert!(downloads.begin(retry).is_err());
        downloads.cancel();
        assert!(job.0.cancel.load(Ordering::Acquire));
        drop(job);
        assert!(downloads.begin(retry).unwrap().is_none());
        let fresh = downloads.begin(downloads.generation()).unwrap().unwrap();
        assert!(!fresh.0.cancel.load(Ordering::Acquire));
    }
}
