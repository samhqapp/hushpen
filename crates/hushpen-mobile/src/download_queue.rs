//! One FIFO for all the repositories using the same phone data folder.
use crate::{DownloadProgress, MobileError, lock};
use hushpen_store::model_files;
use std::path::Path;
use std::sync::{
    Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};

static LIST: Mutex<Vec<Row>> = Mutex::new(Vec::new());
static CHANGED: Condvar = Condvar::new();
const LIMIT: usize = 3;

struct Row {
    key: std::path::PathBuf,
    remaining: u64,
    done: u64,
    total: u64,
}

struct Reservation(std::path::PathBuf);

impl Drop for Reservation {
    fn drop(&mut self) {
        lock(&LIST).retain(|row| row.key != self.0);
        CHANGED.notify_all();
    }
}

pub(crate) fn wake() {
    let _guard = lock(&LIST);
    CHANGED.notify_all();
}

fn reserve(
    data: &Path,
    id: &str,
    needed: u64,
    total: u64,
    free: u64,
) -> Result<Reservation, MobileError> {
    let mut rows = lock(&LIST);
    let key = data.join(id);
    if rows.iter().any(|row| row.key == key) {
        return Err(MobileError::failed("this download is already running"));
    }
    let combined = rows
        .iter()
        .filter(|row| row.key.parent() == Some(data))
        .fold(needed, |bytes, row| bytes.saturating_add(row.remaining));
    if !model_files::has_room(free, combined) {
        let required = combined.saturating_add(combined / 10);
        return Err(MobileError::coded(
            hushpen_core::error::MODEL_NO_SPACE,
            &format!(
                "Downloads need {} MB including spare space. {} MB available.",
                required.div_ceil(1_000_000),
                free / 1_000_000
            ),
        ));
    }
    rows.push(Row {
        key: key.clone(),
        remaining: needed,
        done: total - needed,
        total,
    });
    Ok(Reservation(key))
}

impl Reservation {
    fn wait(&self, cancel: &AtomicBool, progress: Option<&dyn DownloadProgress>) -> bool {
        let mut announced = false;
        loop {
            let rows = lock(&LIST);
            if cancel.load(Ordering::Acquire) {
                return false;
            }
            if rows
                .iter()
                .filter(|row| row.key.parent() == self.0.parent())
                .take(LIMIT)
                .any(|row| row.key == self.0)
            {
                return true;
            }
            if !announced {
                drop(rows);
                if let Some(callback) = progress {
                    callback.queued();
                }
                announced = true;
            } else {
                drop(
                    CHANGED
                        .wait(rows)
                        .unwrap_or_else(|error| error.into_inner()),
                );
            }
        }
    }

    fn update(&self, done: u64) {
        if let Some(row) = lock(&LIST).iter_mut().find(|row| row.key == self.0) {
            row.done = row.done.max(done);
            row.remaining = row.total.saturating_sub(row.done);
        }
    }
}

pub(crate) fn transfer(
    data: &Path,
    id: &str,
    needed: u64,
    total: u64,
    cancel: &AtomicBool,
    progress: Option<&dyn DownloadProgress>,
    mut run: impl FnMut(&dyn Fn(u64)) -> Result<bool, MobileError>,
) -> Result<bool, MobileError> {
    let free = model_files::free_bytes(data).map_err(MobileError::failed)?;
    let slot = reserve(data, id, needed, total, free)?;
    if !slot.wait(cancel, progress) {
        return Ok(false);
    }
    let report = |done| {
        slot.update(done);
        if let Some(callback) = progress {
            callback.bytes(done, total);
        }
    };
    report(total - needed);
    // Android's foreground service watches connectivity and does its own backoff.
    if cfg!(target_os = "ios") {
        for seconds in [2, 4, 8, 16, 32] {
            match run(&report) {
                Err(error)
                    if error
                        .to_string()
                        .starts_with(hushpen_core::error::DOWNLOAD_FAILED) => {}
                result => return result,
            }
            let _wait = CHANGED
                .wait_timeout_while(lock(&LIST), std::time::Duration::from_secs(seconds), |_| {
                    !cancel.load(Ordering::Acquire)
                })
                .unwrap_or_else(|error| error.into_inner());
            if cancel.load(Ordering::Acquire) {
                return Ok(false);
            }
        }
    }
    run(&report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    struct Events(mpsc::Sender<&'static str>);

    impl DownloadProgress for Events {
        fn cancelled(&self) -> bool {
            false
        }
        fn queued(&self) {
            self.0.send("queued").unwrap();
        }
        fn bytes(&self, _: u64, _: u64) {}
        fn verifying(&self) {}
    }

    #[test]
    fn three_at_once_cancel_one_and_failure_releases_next_in_order() {
        let temp = tempfile::tempdir().unwrap();
        let start = |id| reserve(temp.path(), id, 10, 10, 100).unwrap();
        let a = start("speech");
        let b = start("cleanup");
        let c = start("voice");
        let live = AtomicBool::new(false);
        assert!([&a, &b, &c].iter().all(|slot| slot.wait(&live, None)));
        let (tx, rx) = mpsc::channel();
        let events = Events(tx);
        let receive = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let fourth = scope.spawn(|| {
                transfer(temp.path(), "four", 10, 10, &cancel, Some(&events), |_| {
                    panic!("cancelled queue entry ran")
                })
            });
            assert_eq!(receive(), "queued");
            let fifth = scope.spawn(|| {
                transfer(temp.path(), "five", 10, 10, &live, Some(&events), |_| {
                    events.0.send("five").unwrap();
                    Err(MobileError::failed("network"))
                })
            });
            assert_eq!(receive(), "queued");
            let sixth = scope.spawn(|| {
                transfer(temp.path(), "six", 10, 10, &live, Some(&events), |_| {
                    events.0.send("six").unwrap();
                    Ok(true)
                })
            });
            assert_eq!(receive(), "queued");
            cancel.store(true, Ordering::Release);
            wake();
            assert!(!fourth.join().unwrap().unwrap());
            assert!(rx.try_recv().is_err());
            drop(b);
            assert_eq!(receive(), "five");
            assert_eq!(receive(), "six");
            assert!(fifth.join().unwrap().is_err());
            assert!(sixth.join().unwrap().unwrap());
        });
        assert!(reserve(temp.path(), "speech", 1, 1, 100).is_err());
    }

    #[test]
    fn full_disk_counts_pending_bytes_and_restart_counts_only_missing_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let a = reserve(temp.path(), "a", 60, 100, 100).unwrap();
        let err = reserve(temp.path(), "b", 40, 40, 100).err().unwrap();
        assert!(err.to_string().contains("MODEL_NO_SPACE"));
        a.update(90);
        assert!(reserve(temp.path(), "b", 40, 40, 60).is_ok());
    }
}
