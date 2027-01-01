//! The deadlines of the supervisor: the ready timeout, the ping watchdog, the cancel grace, and
//! the wait of a queued job.

use super::{Manager, Restart};
use crate::client::Failure;
use crate::engine_log::Level;
use crate::gpu_pick::Start;
use crate::worker::{Outcome, Protocol, Reply};
use std::collections::VecDeque;
use std::time::Instant;

impl<P: Protocol> Manager<P> {
    /// `due` is when this thread wanted to wake up.
    pub(super) fn tick(&mut self, due: Option<Instant>) {
        let now = Instant::now();
        // Far too late: the whole process stood still, as when a phone pauses an app in the
        // background. Nobody could answer in that time, so the wait for a pong starts again.
        if due.is_some_and(|due| now.duration_since(due) >= self.timing.pong_timeout / 2)
            && let Some(running) = self.running.as_mut()
        {
            running.last_pong = now;
            running.next_ping = now;
        }
        if let Some(reason) = self.broken.take() {
            self.down(&reason, Restart::Backoff);
        }
        if self.running.is_none() && self.next_start.is_some_and(|at| now >= at) {
            self.start_child();
        }
        self.watch_child(now);
        self.expire_pending(now);
    }

    fn watch_child(&mut self, now: Instant) {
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
        if running.start == Start::Early && self.idle_for_move() && crate::gpu_pick::can_move() {
            // The new child loads the same model, now on the GPU.
            self.down("the GPU is measured", Restart::Now);
            return;
        }
        if now.duration_since(running.last_pong) >= self.timing.pong_timeout {
            self.log
                .write(Level::Warn, "WATCHDOG", "no pong, killing the worker");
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
        // until the worker has noticed, with the model still in memory.
        for job in expired {
            self.finish(job, Outcome::Cancelled, "");
        }
        if now >= next_ping {
            let next = now + self.timing.ping_interval;
            if let Some(running) = self.running.as_mut() {
                running.next_ping = next;
            }
            self.write(&P::ping());
        }
    }

    fn idle_for_move(&self) -> bool {
        self.unloading == 0
            && self.sent_loads.is_empty()
            && self.inflight.is_empty()
            && self.pending.is_empty()
    }

    fn expire_pending(&mut self, now: Instant) {
        let mut kept = VecDeque::new();
        for pending in self.pending.drain(..) {
            if now >= pending.deadline {
                let failure = Failure::new(P::UNAVAILABLE, "the worker did not come back in time");
                self.log.write(
                    Level::Warn,
                    "JOB",
                    &format!(
                        "job={} kind={} model=- code={}",
                        pending.job,
                        P::kind(&pending.work),
                        P::UNAVAILABLE
                    ),
                );
                let _ = pending.reply.send(Reply::End(Outcome::Failed(failure)));
            } else {
                kept.push_back(pending);
            }
        }
        self.pending = kept;
    }

    pub(super) fn next_wakeup(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |at: Instant| next = Some(next.map_or(at, |next| next.min(at)));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm_client::LlmWorker;
    use crate::worker::{Cmd, Shared, Signal};
    use crate::worker_manager::{Running, Setup};
    use hushpen_core::llm_protocol::UnloadReason;
    use std::sync::{Arc, mpsc};

    #[test]
    fn migration_waits_for_requested_unload() {
        let (sender, receiver) = mpsc::channel();
        let mut manager = Manager::<LlmWorker>::new(Setup {
            spec: crate::Link::Child(crate::ChildSpec {
                program: "unused".into(),
                args: vec![],
            }),
            timing: crate::Timing::default(),
            log: crate::EngineLog::discard(),
            shared: Arc::new(Shared::new()),
            sender,
            receiver,
        });
        let now = Instant::now();
        manager.running = Some(Running {
            child: None,
            stdin: Box::new(std::io::sink()),
            spawned: now,
            start: Start::Early,
            worked: false,
            ready: true,
            configured: true,
            last_pong: now,
            next_ping: now,
        });
        manager.model = Some("cleanup".into());
        manager.command(Cmd::Unload);
        manager.command(Cmd::Unload);
        assert!(!manager.idle_for_move());
        manager.event(Signal::Unloaded(UnloadReason::Idle));
        assert!(!manager.idle_for_move());
        manager.event(Signal::Unloaded(UnloadReason::Requested));
        assert!(!manager.idle_for_move());
        manager.event(Signal::Unloaded(UnloadReason::Requested));
        assert!(manager.idle_for_move());
        manager.down("move", Restart::Now);
        assert!(!manager.warm);
    }
}
