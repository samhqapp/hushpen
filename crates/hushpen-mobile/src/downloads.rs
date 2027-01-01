//! Downloads the pinned files of each model into its own folder.

use crate::{DownloadProgress, MobileError};
use hushpen_core::catalog::ModelFile;
use hushpen_store::model_files::{self, Check};
use hushpen_store::net::download::{Downloader, Failure, Outcome, Progress, Spec};
use hushpen_store::net::{fetch::UreqFetcher, policy::Policy};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

/// How soon a cancel reaches the running files.
const POLL: Duration = Duration::from_millis(50);
/// A voice of Phonon has 0.26 MB, and there are 30 of them.
const SMALL_FILE: u64 = 2_000_000;
/// How many small files download at the same time.
const AT_ONCE: usize = 6;

#[derive(Default)]
pub(crate) struct Downloads {
    busy: Mutex<std::collections::HashMap<String, std::sync::Arc<AtomicBool>>>,
    generation: Mutex<u64>,
}

pub(crate) struct Busy<'a> {
    owner: &'a Downloads,
    id: String,
    pub(crate) cancel: std::sync::Arc<AtomicBool>,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        crate::lock(&self.owner.busy).remove(&self.id);
    }
}

fn partial(dir: &Path, id: &str, file: &ModelFile) -> PathBuf {
    dir.join(format!("{id}-{}.download", file.file.replace('/', "_")))
}

pub(crate) fn remaining(path: &Path, bytes: u64) -> u64 {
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
    pub(crate) fn stop(&self, id: &str) {
        if let Some(cancel) = crate::lock(&self.busy).get(id) {
            cancel.store(true, Ordering::Release);
            crate::download_queue::wake();
        }
    }

    pub(crate) fn cancel(&self) {
        let mut generation = crate::lock(&self.generation);
        *generation = generation.wrapping_add(1);
        for cancel in crate::lock(&self.busy).values() {
            cancel.store(true, Ordering::Release);
        }
        crate::download_queue::wake();
    }

    pub(crate) fn generation(&self) -> u64 {
        *crate::lock(&self.generation)
    }

    // Serialize the reset with cancellation, including cancellation before worker entry.
    pub(crate) fn begin(&self, expected: u64, id: &str) -> Result<Option<Busy<'_>>, MobileError> {
        let generation = crate::lock(&self.generation);
        if *generation != expected {
            return Ok(None);
        }
        self.claim(id).map(Some)
    }

    pub(crate) fn claim(&self, id: &str) -> Result<Busy<'_>, MobileError> {
        let mut busy = crate::lock(&self.busy);
        if busy.contains_key(id) {
            return Err(MobileError::failed("this download is already running"));
        }
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        busy.insert(id.to_owned(), cancel.clone());
        Ok(Busy {
            owner: self,
            id: id.to_owned(),
            cancel,
        })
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
        let Some(job) = self.begin(self.generation(), id)? else {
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
        if progress.is_some_and(|callback| callback.cancelled()) {
            return Ok(false);
        }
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
        let before = total - missing.iter().map(|(file, _)| file.bytes).sum::<u64>();
        let specs: Vec<_> = missing
            .into_iter()
            .map(|(file, partial)| Spec {
                url: file.url.clone(),
                bytes: file.bytes,
                sha256: file.sha256.clone(),
                partial,
                dest: dir.join(&file.file),
            })
            .collect();
        let policy = Policy::model_download();
        let downloader = || {
            let fetcher = UreqFetcher::with_token(&policy, token.map(str::to_owned));
            Downloader::new(policy, Box::new(fetcher))
        };
        crate::download_queue::transfer(data, id, needed, total, &self.cancel, progress, |report| {
            fetch_all(&specs, &downloader, &self.cancel, &mut |step| match step {
                Progress::Bytes { done, .. } => report(before + done),
                Progress::Verifying => {
                    if let Some(progress) = progress {
                        progress.verifying()
                    }
                }
            })
        })
    }
}

/// Fetches the large files one after the other, then the small ones several at a time, and
/// reports all of them as one download. Each worker keeps its connection for its next file:
/// opening one takes longer than a small file. False when the person stopped it.
fn fetch_all(
    specs: &[Spec],
    downloader: &(dyn Fn() -> Downloader + Sync),
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
) -> Result<bool, MobileError> {
    let total = specs.iter().map(|spec| spec.bytes).sum();
    // The size shows before the first connection is there.
    report(Progress::Bytes { done: 0, total });
    let mut held = vec![0; specs.len()];
    let mut unchecked = specs.len();
    let mut step = |index: usize, step| match step {
        // The downloader includes the resumed part of a file in its own byte count.
        Progress::Bytes { done, .. } => {
            held[index] = done;
            report(Progress::Bytes {
                done: held.iter().sum(),
                total,
            });
        }
        // Every file is checked while it arrives. Only the end of the last check is a state of its own.
        Progress::Verifying => {
            held[index] = specs[index].bytes;
            unchecked -= 1;
            if unchecked == 0 {
                report(Progress::Verifying);
            }
        }
    };
    let (small, large): (Vec<_>, Vec<_>) =
        (0..specs.len()).partition(|index| specs[*index].bytes <= SMALL_FILE);
    for (files, workers) in [(large, 1), (small, AT_ONCE)] {
        let workers = workers.min(files.len());
        let next = AtomicUsize::new(0);
        // Ends every running file, because the person cancelled or another file failed.
        let ended = AtomicBool::new(cancel.load(Ordering::Acquire));
        let work = |send: &dyn Fn(usize, Progress)| {
            let downloader = downloader();
            while !ended.load(Ordering::Acquire) {
                let Some(&index) = files.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    return Ok(true);
                };
                let done = downloader
                    .run_retaining_partial_on_cancel(&specs[index], &ended, &mut |step| {
                        send(index, step)
                    })
                    .inspect_err(|_| ended.store(true, Ordering::Release))?;
                if done != Outcome::Done {
                    break;
                }
            }
            Ok(false)
        };
        // The app hears of the progress on the thread that asked for the download.
        let results: Vec<Result<bool, Failure>> = std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::channel();
            let running: Vec<_> = (0..workers)
                .map(|_| {
                    let (sender, work) = (sender.clone(), &work);
                    scope.spawn(move || {
                        work(&|index, step| {
                            let _ = sender.send((index, step));
                        })
                    })
                })
                .collect();
            drop(sender);
            loop {
                match receiver.recv_timeout(POLL) {
                    Ok((index, progress)) => step(index, progress),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if cancel.load(Ordering::Acquire) {
                    ended.store(true, Ordering::Release);
                }
            }
            running
                .into_iter()
                .map(|worker| {
                    worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        // The failure comes before the files that ended because of it.
        let done: Vec<bool> = results
            .into_iter()
            .collect::<Result<_, _>>()
            .map_err(|failure| MobileError::coded(failure.code, &failure.detail))?;
        if done.contains(&false) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_store::net::test_server::{TestServer, respond_open};

    fn local() -> Downloader {
        let policy = Policy::loopback();
        Downloader::new(policy, Box::new(UreqFetcher::new(&policy)))
    }

    fn spec(server: &TestServer, folder: &Path, name: &str, body: &[u8]) -> Spec {
        let sample = folder.join("sample");
        std::fs::write(&sample, body).unwrap();
        Spec {
            url: server.url(&format!("/{name}")),
            bytes: body.len() as u64,
            sha256: model_files::hash_file(&sample, |_| true).unwrap(),
            partial: folder.join(format!("{name}.download")),
            dest: folder.join(name),
        }
    }

    #[test]
    fn many_small_files_share_their_connections_and_show_as_one_download() {
        let server = TestServer::keep_alive(|request, stream| {
            // Hugging Face sends each file on to its store.
            if let Some(name) = request.path.strip_prefix("/to/") {
                respond_open(stream, "200 OK", &[], &name.repeat(5000).into_bytes());
            } else {
                let there = format!("/to{}", request.path);
                respond_open(stream, "302 Found", &[("Location", there)], b"Found");
            }
        });
        let folder = tempfile::tempdir().unwrap();
        let mut specs: Vec<_> = (10..40)
            .map(|name| {
                let name = name.to_string();
                spec(
                    &server,
                    folder.path(),
                    &name,
                    &name.repeat(5000).into_bytes(),
                )
            })
            .collect();
        // One that an earlier try left complete.
        std::fs::write(&specs[3].partial, "13".repeat(5000)).unwrap();
        let mut steps = Vec::new();
        let done = fetch_all(&specs, &local, &AtomicBool::new(false), &mut |step| {
            steps.push(step);
        });
        assert!(done.unwrap());
        assert!(specs.iter().all(|spec| spec.dest.exists()));
        assert!(server.connections() <= AT_ONCE, "{}", server.connections());

        let total = 30 * 10_000;
        let bytes = |done| Progress::Bytes { done, total };
        assert_eq!(steps.first(), Some(&bytes(0)));
        assert_eq!(steps.pop(), Some(Progress::Verifying));
        let rising: Vec<_> = steps
            .iter()
            .map(|step| match step {
                Progress::Bytes { done, .. } => *done,
                Progress::Verifying => panic!("checking shows before the end"),
            })
            .collect();
        assert!(rising.is_sorted());

        // One bad file ends the download with its reason, and the good ones stay.
        for spec in &specs {
            std::fs::remove_file(&spec.dest).unwrap();
        }
        specs[29].sha256 = "0".repeat(64);
        let failed = fetch_all(&specs, &local, &AtomicBool::new(false), &mut |_| {});
        let reason = failed.unwrap_err().to_string();
        assert!(reason.contains("MODEL_HASH_MISMATCH"), "{reason}");
        assert!(specs[0].dest.exists());
        assert!(!specs[29].dest.exists());
        assert!(!fetch_all(&specs, &local, &AtomicBool::new(true), &mut |_| {}).unwrap());
    }

    #[test]
    fn a_failed_file_ends_the_others_at_once_and_so_does_a_cancel() {
        // All files but one send a part and then nothing more.
        let server = TestServer::start(|request, stream| {
            if request.path == "/gone" {
                std::thread::sleep(Duration::from_millis(300));
                respond_open(stream, "404 Not Found", &[], b"");
            } else if request.path == "/headers" {
                std::thread::sleep(Duration::from_secs(10));
            } else {
                let part = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc";
                let _ = std::io::Write::write_all(stream, part);
                std::thread::sleep(Duration::from_secs(15));
            }
        });
        let folder = tempfile::tempdir().unwrap();
        let mut specs: Vec<_> = ["one", "two", "three", "four", "headers", "gone"]
            .map(|name| spec(&server, folder.path(), name, &[7; 100]))
            .into();
        let began = std::time::Instant::now();
        let failed = fetch_all(&specs, &local, &AtomicBool::new(false), &mut |_| {});
        let reason = failed.unwrap_err().to_string();
        assert!(reason.contains("404"), "{reason}");
        assert!(began.elapsed() < Duration::from_secs(5));

        specs.pop();
        let cancel = AtomicBool::new(false);
        let began = std::time::Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                cancel.store(true, Ordering::Release);
            });
            assert!(!fetch_all(&specs, &local, &cancel, &mut |_| {}).unwrap());
        });
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn restart_in_the_middle_resumes_the_partial_and_checks_the_hash() {
        let server = TestServer::start(|request, stream| {
            assert_eq!(request.range_from, Some(3));
            hushpen_store::net::test_server::respond_with_range(stream, request, b"abcdef");
        });
        let folder = tempfile::tempdir().unwrap();
        let file = spec(&server, folder.path(), "speech", b"abcdef");
        std::fs::write(&file.partial, b"abc").unwrap();
        let cancelled = AtomicBool::new(false);
        let fetch = || fetch_all(std::slice::from_ref(&file), &local, &cancelled, &mut |_| {});
        assert!(fetch().unwrap());
        assert_eq!(std::fs::read(&file.dest).unwrap(), b"abcdef");
        model_files::remove(&file.dest).unwrap();
        std::fs::write(&file.partial, b"bad").unwrap();
        assert!(
            fetch()
                .unwrap_err()
                .to_string()
                .contains("MODEL_HASH_MISMATCH")
        );
        assert!(!file.dest.exists());
    }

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
        // A failed file ends the others, so the good one comes first.
        assert!(
            downloads
                .run(tmp.path(), "voice", &dir, &files[..1], None)
                .unwrap()
        );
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
        assert!(downloads.begin(batch, "a").unwrap().is_none());
        let retry = downloads.generation();
        let job = downloads.begin(retry, "a").unwrap().unwrap();
        assert!(downloads.begin(retry, "a").is_err());
        downloads.cancel();
        assert!(job.cancel.load(Ordering::Acquire));
        drop(job);
        assert!(downloads.begin(retry, "a").unwrap().is_none());
        let fresh = downloads
            .begin(downloads.generation(), "a")
            .unwrap()
            .unwrap();
        assert!(!fresh.cancel.load(Ordering::Acquire));
    }
}
