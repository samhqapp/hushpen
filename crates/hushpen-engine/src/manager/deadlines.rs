//! The deadlines of the supervisor: the ready timeout, the ping watchdog, the cancel grace, and
//! the wait of a queued job.

use super::{Manager, Restart};
use crate::client::{Failure, JobOutcome, Work};
use crate::engine_log::Level;
use crate::gpu_pick::Start;
use hushpen_core::error;
use hushpen_core::protocol::Request;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

// Allow two cold shader compilations (the probe allows 60 s). The RX 570 took
// 0.31 s for 5 s and 6.81 s for ~240 s. Even twice the audio duration is over
// 30 times the slower rate. Leave another minute for startup and contention.
const LOAD_LIMIT: Duration = Duration::from_secs(120);

pub(super) fn audio_budget(ms: u64) -> Duration {
    Duration::from_secs(60) + Duration::from_millis(ms.saturating_mul(2))
}

pub(super) fn decode_budget(work: &Work) -> Option<Duration> {
    let spec = match work {
        Work::Live {
            finished: false, ..
        } => return None,
        Work::Live { spec, .. } | Work::Wav(spec) => spec,
        // The first progress event supplies the duration for media imports.
        Work::Import(_) => return Some(LOAD_LIMIT),
    };
    // Session recordings are mono 16-bit PCM. Include the header and round up.
    let bytes_per_second = u64::from(crate::wav::SAMPLE_RATE) * 2;
    Some(spec.wav_path.metadata().map_or(LOAD_LIMIT, |file| {
        audio_budget(file.len().saturating_mul(1000).div_ceil(bytes_per_second))
    }))
}

impl Manager {
    // Only time the operation at the front. A long import or an open microphone
    // can legitimately hold up every load and recording behind it.
    fn gpu_stalled(&self, now: Instant) -> bool {
        let job = self.inflight.values().min_by_key(|job| job.sent);
        if let Some(load) = self.sent_loads.front()
            && job.is_none_or(|job| load.sent <= job.sent)
        {
            return load.spec.gpu
                && now.duration_since(load.sent.max(self.model_progress)) >= LOAD_LIMIT;
        }
        self.gpu
            && job.is_some_and(|job| {
                job.gpu_budget.is_some_and(|budget| {
                    now.duration_since(job.sent.max(self.model_progress)) >= budget
                })
            })
    }

    /// `due` is when this thread wanted to wake up.
    pub(super) fn tick(&mut self, due: Option<Instant>) {
        let now = Instant::now();
        // Far too late: the whole process stood still, as when a phone pauses an app in the
        // background. Nobody could answer in that time, so the wait for a pong starts again.
        if due.is_some_and(|due| now.duration_since(due) >= self.timing.pong_timeout / 2)
            && let Some(running) = self.running.as_mut()
        {
            running.last_pong = now;
            self.model_progress = now;
            running.next_ping = now;
        }
        if let Some(reason) = self.broken.take() {
            self.down(&reason, Restart::Backoff);
        }
        if self.running.is_none() && self.next_start.is_some_and(|at| now >= at) {
            self.start_child();
        }
        self.watch_child(now);
        if let (Some(upload), Some(running)) = (&mut self.remote_upload, &mut self.running) {
            match upload.pump(&mut running.stdin) {
                Ok(true) => {
                    let job = upload.job;
                    self.remote_upload = None;
                    self.write(&Request::FinishLive { job });
                }
                Ok(false) => {}
                Err(error) => self.broken = Some(format!("live audio upload failed: {error}")),
            }
        }
        self.expire_pending(now);
    }

    pub(super) fn watch_child(&mut self, now: Instant) {
        let Some(running) = self.running.as_ref() else {
            return;
        };
        if !running.ready {
            if now.duration_since(running.spawned) >= self.timing.ready_timeout {
                self.down("no ready message", Restart::Backoff);
            }
            return;
        }
        if self.idle_without_ping() {
            return;
        }
        if running.start == Start::Picked && self.gpu_stalled(now) {
            self.down("GPU model stopped making progress", Restart::Backoff);
            return;
        }
        let idle =
            self.sent_loads.is_empty() && self.inflight.is_empty() && self.pending.is_empty();
        if running.start == Start::Early && idle && crate::gpu_pick::can_move() {
            // The new child loads the same model, now on the GPU.
            self.down("the GPU is measured", Restart::Now);
            return;
        }
        if now.duration_since(running.last_pong) >= self.timing.pong_timeout {
            self.log
                .write(Level::Warn, "WATCHDOG", "no pong, killing the engine");
            self.down("no pong", Restart::Backoff);
            return;
        }
        let next_ping = running.next_ping;
        let expired: Vec<u64> = self
            .inflight
            .iter()
            .filter(|(_, job)| job.cancel_deadline.is_some_and(|deadline| now >= deadline))
            .map(|(job, _)| *job)
            .collect();
        if !expired.is_empty() && !matches!(self.spec, crate::Link::InProcess(_)) {
            self.down("cancel did not settle", Restart::Now);
            return;
        }
        // Nothing stops a thread from outside. Its caller goes on now, and the next job waits
        // until the engine has noticed, with the model still in memory.
        for job in expired {
            self.finish(job, JobOutcome::Cancelled, None);
        }
        if now >= next_ping {
            let next = now + self.timing.ping_interval;
            if let Some(running) = self.running.as_mut() {
                running.next_ping = next;
            }
            self.write(&Request::Ping);
        }
    }

    fn expire_pending(&mut self, now: Instant) {
        let mut kept = VecDeque::new();
        for pending in self.pending.drain(..) {
            if now >= pending.deadline {
                let failure = Failure::new(
                    error::ENGINE_UNAVAILABLE,
                    "the engine did not come back in time",
                );
                self.log.write(
                    Level::Warn,
                    "JOB",
                    &format!(
                        "job={} model=- threads=- code={}",
                        pending.job,
                        error::ENGINE_UNAVAILABLE
                    ),
                );
                let _ = pending.reply.send(JobOutcome::Failed(failure));
            } else {
                kept.push_back(pending);
            }
        }
        self.pending = kept;
    }

    pub(super) fn next_wakeup(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |at: Instant| next = Some(next.map_or(at, |next| next.min(at)));
        if let Some(upload) = &self.remote_upload {
            consider(upload.deadline);
            if upload.more {
                consider(Instant::now());
            } else if upload.watcher.is_none() {
                // Preserve live streaming on filesystems without native notifications.
                consider(Instant::now() + std::time::Duration::from_millis(25));
            } else {
                // Backup for a watcher that lags or misses events (see server::WATCH_BACKUP).
                consider(Instant::now() + crate::server::WATCH_BACKUP);
            }
        }
        match &self.running {
            None => {
                if let Some(at) = self.next_start {
                    consider(at);
                }
            }
            Some(running) if !running.ready => {
                consider(running.spawned + self.timing.ready_timeout);
            }
            Some(running) => {
                if !self.idle_without_ping() {
                    consider(running.next_ping);
                    consider(running.last_pong + self.timing.pong_timeout);
                }
                for job in self.inflight.values() {
                    if let Some(at) = job.cancel_deadline {
                        consider(at);
                    }
                }
            }
        }
        for pending in &self.pending {
            consider(pending.deadline);
        }
        if self.broken.is_some() {
            consider(Instant::now());
        }
        next
    }
}
