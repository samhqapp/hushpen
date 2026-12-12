use super::{CancelToken, EngineClient, Failure, JOB_TIMEOUT, JobOutcome, Routing, TranscribeSpec};
use crate::models::Spawner;
use hushpen_core::error::ENGINE_UNAVAILABLE;
use hushpen_engine::{JobHandle, LoadSpec, PartialSink};
use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

/// Paired live runs take turns in the order they were spoken, as batch runs do (PR #21): a
/// host serves one speech job at a time, so the next run connects once the one before has its
/// text. Its audio waits in its WAV file meanwhile.
#[derive(Default)]
pub struct Turns {
    /// The last number given out, and the runs in line, oldest first.
    line: Mutex<(u64, VecDeque<u64>)>,
    changed: Condvar,
}

impl Turns {
    /// A place at the end of the line. Take it on the UI thread, in the order runs start.
    pub fn take(self: &Arc<Self>) -> Turn {
        let mut line = self.lock();
        line.0 += 1;
        let id = line.0;
        line.1.push_back(id);
        Turn {
            turns: Arc::clone(self),
            id,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (u64, VecDeque<u64>)> {
        self.line
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A run's place in line. Dropping it lets the next run go.
pub struct Turn {
    turns: Arc<Turns>,
    id: u64,
}

impl Turn {
    /// Waits until every older run is done. False when `token` cancels first.
    pub fn wait(&self, token: &CancelToken) -> bool {
        let turns = Arc::clone(&self.turns);
        token.on_cancel(move || {
            // Synchronize with the check before wait so a cancellation cannot be missed.
            let _line = turns.lock();
            turns.changed.notify_all();
        });
        let mut line = self.turns.lock();
        while line.1.front() != Some(&self.id) && !token.is_cancelled() {
            line = self
                .turns
                .changed
                .wait(line)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        !token.is_cancelled()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.turns.lock().1.retain(|id| *id != self.id);
        self.turns.changed.notify_all();
    }
}

#[derive(Default)]
struct Recording {
    closed: Option<Instant>,
    live: Option<(EngineClient, u64)>,
}

#[derive(Default)]
pub(crate) struct Completion {
    recording: Mutex<Recording>,
    changed: Condvar,
}

impl Completion {
    fn lock(&self) -> std::sync::MutexGuard<'_, Recording> {
        self.recording.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn finish(&self) {
        let mut recording = self.lock();
        recording.closed = Some(Instant::now());
        if let Some((client, id)) = recording.live.take() {
            client.finish_live(id);
        }
        self.changed.notify_all();
    }
}

pub(crate) enum LiveJob {
    Local(JobHandle),
    Routed {
        closed: Arc<Completion>,
        answer: Receiver<JobOutcome>,
    },
}

impl LiveJob {
    pub fn finish(self, token: &CancelToken) -> JobOutcome {
        match self {
            Self::Local(job) => {
                job.finish_live();
                job.wait()
            }
            Self::Routed { closed, answer } => {
                closed.finish();
                answer
                    .recv_timeout(super::LOAD_TIMEOUT + JOB_TIMEOUT)
                    .unwrap_or_else(|_| {
                        token.cancel();
                        unavailable("The paired speech job did not finish.")
                    })
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct Capture {
    closed: Arc<Completion>,
    until: Instant,
    partial: PartialSink,
}

impl Capture {
    pub fn new(partial: PartialSink) -> Self {
        Self {
            closed: Arc::default(),
            until: Instant::now() + hushpen_core::dictation::PAIRED_CAPTURE_TIMEOUT,
            partial,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        self,
        route: Routing,
        load: LoadSpec,
        spec: TranscribeSpec,
        local: Option<EngineClient>,
        token: Arc<CancelToken>,
        notice: impl FnMut(String) + Send + 'static,
        spawn: &Spawner,
    ) -> io::Result<LiveJob> {
        let (reply, answer) = mpsc::channel();
        let closed = Arc::clone(&self.closed);
        let turn = route.live_turn();
        spawn(Box::new(move || {
            if !turn.wait(&token) {
                let _ = reply.send(JobOutcome::Cancelled);
                return;
            }
            let local_capture = self.clone();
            let local = Arc::new(move |spec: TranscribeSpec, token: Arc<CancelToken>| {
                let Some(client) = &local else {
                    return unavailable(
                        "The selected speech model is unavailable on this computer.",
                    );
                };
                local_capture
                    .decode(client, &spec, &token, true)
                    .unwrap_or_else(|| unavailable("The local speech job timed out."))
            });
            let result = route.speech(load, spec, token, local, Some(&self), notice);
            drop(turn);
            let _ = reply.send(result);
        }))?;
        Ok(LiveJob::Routed { closed, answer })
    }

    pub(super) fn wait_for_wav(&self, token: &CancelToken) -> Result<(), String> {
        let closed = Arc::clone(&self.closed);
        token.on_cancel(move || {
            let _state = closed.lock();
            closed.changed.notify_all();
        });
        let (state, _) = self
            .closed
            .changed
            .wait_timeout_while(
                self.closed.lock(),
                self.until.saturating_duration_since(Instant::now()),
                |state| state.closed.is_none() && !token.is_cancelled(),
            )
            .unwrap_or_else(|p| p.into_inner());
        if token.is_cancelled() || state.closed.is_none() {
            return Err("did not finish recording.".into());
        }
        Ok(())
    }

    pub(super) fn decode(
        &self,
        client: &EngineClient,
        spec: &TranscribeSpec,
        token: &Arc<CancelToken>,
        supports_live: bool,
    ) -> Option<JobOutcome> {
        if !supports_live {
            return match self.wait_for_wav(token) {
                Ok(()) => batch(client, spec, token),
                Err(_) if token.is_cancelled() => Some(JobOutcome::Cancelled),
                Err(_) => None,
            };
        }
        let job = client.transcribe_live(spec.clone(), Arc::clone(&self.partial));
        let started = Instant::now();
        cancel_with(token, client, &job);
        {
            let mut recording = self.closed.lock();
            if recording.closed.is_some() {
                job.finish_live();
            } else {
                recording.live = Some((client.clone(), job.id()));
            }
        }
        // Stop sends FinishLive directly. Bound the wait by the post-stop deadline
        // even when Stop arrives just after this thread starts waiting.
        let result = loop {
            let deadline = self
                .closed
                .lock()
                .closed
                .map_or(self.until, |at| at.max(started) + JOB_TIMEOUT);
            let left = deadline.saturating_duration_since(Instant::now());
            if token.is_cancelled() {
                break Some(JobOutcome::Cancelled);
            }
            if left.is_zero() {
                job.cancel();
                break None;
            }
            let wait = left.min(JOB_TIMEOUT);
            let before = Instant::now();
            if let Some(done) = job.wait_timeout(wait) {
                break Some(done);
            }
            if before.elapsed() < wait {
                break None; // The supervisor disconnected.
            }
        };
        self.closed.lock().live = None;
        result
    }
}

pub(super) fn batch(
    client: &EngineClient,
    spec: &TranscribeSpec,
    token: &Arc<CancelToken>,
) -> Option<JobOutcome> {
    let job = client.transcribe_with_progress(spec.clone(), token.speech_progress());
    cancel_with(token, client, &job);
    job.wait_timeout(JOB_TIMEOUT)
}

fn cancel_with(token: &CancelToken, client: &EngineClient, job: &JobHandle) {
    let id = job.id();
    let client = client.clone();
    token.on_cancel(move || client.cancel(id));
}

fn unavailable(message: &'static str) -> JobOutcome {
    JobOutcome::Failed(Failure::new(ENGINE_UNAVAILABLE, message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn stop_before_fallback_still_releases_the_wav_and_cancel_wakes_a_waiter() {
        let capture = Capture::new(Arc::new(|_| {}));
        capture.closed.finish();
        assert!(capture.wait_for_wav(&CancelToken::default()).is_ok());

        let capture = Capture::new(Arc::new(|_| {}));
        let token = Arc::new(CancelToken::default());
        let cancel = Arc::clone(&token);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            tx.send(capture.wait_for_wav(&token)).unwrap();
        });
        cancel.cancel();
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap().is_err());
    }

    /// Two live runs on one paired host: the second starts while the first still transcribes.
    /// Before the line, the second connected at once and the host refused it. Now it waits,
    /// and both give their text in the order they were spoken.
    #[test]
    fn two_overlapping_live_runs_both_give_text_in_spoken_order() {
        let turns = Arc::new(Turns::default());
        let log = Arc::new(Mutex::new(Vec::new()));
        let busy = Arc::new(AtomicBool::new(false));
        let run = |name: &'static str, turn: Turn| {
            let (log, busy) = (Arc::clone(&log), Arc::clone(&busy));
            std::thread::spawn(move || {
                assert!(turn.wait(&CancelToken::default()));
                // The one-client host: a second job at the same time fails.
                assert!(
                    !busy.swap(true, Ordering::AcqRel),
                    "{name} found the host busy"
                );
                std::thread::sleep(Duration::from_millis(100));
                log.lock().unwrap().push(format!("{name} words"));
                busy.store(false, Ordering::Release);
            })
        };
        let first = run("first", turns.take());
        std::thread::sleep(Duration::from_millis(20));
        let second = run("second", turns.take());
        first.join().unwrap();
        second.join().unwrap();
        assert_eq!(*log.lock().unwrap(), ["first words", "second words"]);
    }

    #[test]
    fn a_cancelled_run_in_line_stops_waiting_and_lets_the_next_one_go() {
        let turns = Arc::new(Turns::default());
        let first = turns.take();
        let cancelled = turns.take();
        let third = turns.take();
        let token = CancelToken::default();
        token.cancel();
        assert!(!cancelled.wait(&token));
        drop(cancelled);
        drop(first);
        assert!(third.wait(&CancelToken::default()));
    }
}
