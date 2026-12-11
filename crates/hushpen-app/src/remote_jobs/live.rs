use super::{CancelToken, EngineClient, Failure, JOB_TIMEOUT, JobOutcome, Routing, TranscribeSpec};
use crate::models::Spawner;
use hushpen_core::error::ENGINE_UNAVAILABLE;
use hushpen_engine::{JobHandle, LoadSpec, PartialSink};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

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
        let mut line = self.turns.lock();
        loop {
            if line.1.front() == Some(&self.id) {
                return true;
            }
            if token.is_cancelled() {
                return false;
            }
            line = self
                .turns
                .changed
                .wait_timeout(line, Duration::from_millis(50))
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.turns.lock().1.retain(|id| *id != self.id);
        self.turns.changed.notify_all();
    }
}

pub(crate) enum LiveJob {
    Local(JobHandle),
    Routed {
        closed: Arc<AtomicBool>,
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
                closed.store(true, Ordering::Release);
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
    closed: Arc<AtomicBool>,
    until: Instant,
    partial: PartialSink,
}

impl Capture {
    pub fn new(partial: PartialSink) -> Self {
        Self {
            closed: Arc::new(AtomicBool::new(false)),
            until: Instant::now() + Duration::from_secs(61 * 60),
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
        while !self.closed.load(Ordering::Acquire) {
            if token.is_cancelled() || Instant::now() >= self.until {
                return Err("did not finish recording.".into());
            }
            std::thread::sleep(Duration::from_millis(25));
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
        let job = if supports_live {
            let job = client.transcribe_live(spec.clone(), Arc::clone(&self.partial));
            cancel_with(token, client, &job);
            Some(job)
        } else {
            None
        };
        let poll = Duration::from_millis(25);
        while !self.closed.load(Ordering::Acquire) {
            if token.is_cancelled() {
                return Some(JobOutcome::Cancelled);
            }
            if Instant::now() >= self.until {
                if let Some(job) = &job {
                    job.cancel();
                }
                return None;
            }
            if let Some(job) = &job {
                if let Some(done) = job.wait_timeout(poll) {
                    return Some(done);
                }
            } else {
                std::thread::sleep(poll);
            }
        }
        if token.is_cancelled() {
            return Some(JobOutcome::Cancelled);
        }
        match job {
            Some(job) => {
                job.finish_live();
                let result = job.wait_timeout(JOB_TIMEOUT);
                if result.is_none() {
                    job.cancel();
                }
                result
            }
            None => batch(client, spec, token),
        }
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
