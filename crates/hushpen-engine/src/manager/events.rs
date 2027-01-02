//! Events from the child: ready, progress, loaded, results, and errors, and the job lines of
//! `engine.log`.

use super::{Inflight, LoadEntry, Manager, Restart};
use crate::client::{Failure, ImportProgress, JobOutcome, Loaded, Transcription};
use crate::engine_log::Level;
use crate::server::model_name;
use hushpen_core::protocol::{Event, PROTOCOL_VERSION};
use hushpen_core::{error, memory};
use std::time::Instant;

impl Manager {
    pub(super) fn event(&mut self, event: Event) {
        if !matches!(event, Event::Pong | Event::Ready { .. }) {
            self.model_progress = Instant::now();
        }
        match event {
            Event::Ready { protocol, .. } if protocol != PROTOCOL_VERSION => {
                self.down("protocol mismatch", Restart::Backoff);
            }
            Event::Ready {
                version,
                gpu,
                remote_live,
                ..
            } => {
                self.shared
                    .update(|status| status.remote_live = remote_live);
                self.on_ready(&version, gpu);
            }
            Event::Pong => {
                if let Some(running) = self.running.as_mut() {
                    running.last_pong = Instant::now();
                }
            }
            Event::Loading { .. } | Event::Segment { .. } => {}
            Event::Partial { job, text } => {
                if let Some(inflight) = self.inflight.get(&job)
                    && inflight.cancel_deadline.is_none()
                    && let super::Work::Live { partial, .. } = &inflight.work
                {
                    partial(text);
                }
            }
            Event::Progress {
                job,
                fraction,
                audio_ms,
            } => {
                if let Some(inflight) = self.inflight.get_mut(&job)
                    && inflight.gpu_budget.is_some()
                    && let Some(ms) = audio_ms
                {
                    inflight.gpu_budget = Some(super::deadlines::audio_budget(ms));
                }
                if let Some(inflight) = self.inflight.get(&job)
                    && inflight.cancel_deadline.is_none()
                    && let Some(progress) = &inflight.progress
                {
                    progress(ImportProgress {
                        fraction: fraction.clamp(0.0, 1.0) as f32,
                        audio_ms,
                    });
                }
            }
            Event::Loaded { model, ms, gpu } => {
                let Some(entry) = self.sent_loads.pop_front() else {
                    return;
                };
                if entry.discarded {
                    self.publish();
                    return;
                }
                self.log.write(
                    Level::Info,
                    "LOADED",
                    &format!(
                        "model={model} threads={} gpu={} ms={ms}{}",
                        entry.spec.threads,
                        on_off(gpu),
                        self.device(gpu)
                    ),
                );
                self.model = Some(model.clone());
                self.gpu = gpu;
                self.current = Some(entry.spec);
                self.current_auto_language = entry.auto_language;
                self.held_back = None;
                let now = Instant::now();
                self.shared.update(|status| {
                    status.last_used = Some(now);
                    status.last_load = Some((now, ms));
                });
                // The status is published before the answer, so a caller that reads it next sees the model.
                self.publish();
                if let Some(reply) = entry.reply {
                    let _ = reply.send(Ok(Loaded { model, ms, gpu }));
                }
            }
            Event::Result {
                job,
                text,
                language,
                segments,
                audio_ms,
                ms,
            } => self.finish(
                job,
                JobOutcome::Done(Transcription {
                    text,
                    language,
                    segments,
                    audio_ms,
                    decode_ms: ms,
                }),
                Some((audio_ms, ms)),
            ),
            Event::Cancelled { job } => self.finish(job, JobOutcome::Cancelled, None),
            Event::Error {
                job: Some(job),
                code,
                params,
            } => {
                if code == error::ENGINE_CRASHED
                    && self.gpu
                    && self.inflight.contains_key(&job)
                    && self
                        .running
                        .as_ref()
                        .is_some_and(|r| r.start == crate::gpu_pick::Start::Picked)
                {
                    self.down("GPU transcription failed", Restart::Backoff);
                    return;
                }
                let failure = failure_from(code, &params);
                self.finish(job, JobOutcome::Failed(failure), None);
            }
            Event::Error {
                job: None,
                code,
                params,
            } => {
                let failure = failure_from(code.clone(), &params);
                if code == error::ENGINE_LOAD_FAILED
                    && let Some(entry) = self.sent_loads.pop_front()
                {
                    self.log.write(
                        Level::Warn,
                        "LOAD_FAILED",
                        &format!("model={} code={code}", model_name(&entry.spec.path)),
                    );
                    self.publish();
                    if let Some(reply) = entry.reply {
                        let _ = reply.send(Err(failure));
                    }
                } else {
                    self.log
                        .write(Level::Warn, "ENGINE_ERROR", &format!("code={code}"));
                }
            }
        }
    }

    /// ` device="AMD Radeon RX 570 Series"` for a local child; a paired device logs its own.
    fn device(&self, gpu: bool) -> String {
        if self.spec.is_remote() {
            String::new()
        } else {
            format!(" device=\"{}\"", crate::gpu_pick::device(gpu))
        }
    }

    fn on_ready(&mut self, version: &str, gpu: bool) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        if running.ready {
            return;
        }
        let now = Instant::now();
        running.ready = true;
        running.last_pong = now;
        running.next_ping = now + self.timing.ping_interval;
        let pid = running.child.as_ref().map_or(0, std::process::Child::id);
        self.log.write(
            Level::Info,
            "READY",
            &format!(
                "pid={pid} version={version} gpu_available={}{}",
                on_off(gpu),
                self.device(gpu)
            ),
        );
        // A restart brings the dictation model back without anyone asking, when memory allows.
        let retry_first = self
            .pending
            .front()
            .and_then(|job| job.retry_sent)
            .is_some_and(|sent| {
                self.unsent_loads
                    .front()
                    .is_none_or(|load| sent < load.sent)
            });
        if (self.unsent_loads.is_empty() || retry_first)
            && let Some(spec) = self.current.clone()
        {
            self.held_back = self.reload_refusal(&spec);
            match &self.held_back {
                Some(why) => self.log.write(Level::Warn, "RELOAD_HELD", why),
                None => self.send_load(LoadEntry {
                    spec,
                    auto_language: self.current_auto_language,
                    sent: now,
                    discarded: false,
                    reply: None,
                }),
            }
        }
        while let Some(entry) = self.unsent_loads.pop_front() {
            while self
                .pending
                .front()
                .and_then(|job| job.retry_sent)
                .is_some_and(|sent| sent < entry.sent)
            {
                if let Some(pending) = self.pending.pop_front() {
                    self.send_job(pending.job, pending.work, pending.progress, pending.reply);
                }
            }
            self.send_load(entry);
        }
        while let Some(pending) = self.pending.pop_front() {
            self.send_job(pending.job, pending.work, pending.progress, pending.reply);
        }
        self.publish();
    }

    /// D-59: a local child reloads only when 10% of RAM stays free after the load. Load before
    /// you speak skips the check. A paired server checks its own memory.
    fn reload_refusal(&self, spec: &crate::LoadSpec) -> Option<String> {
        if spec.keep || !matches!(self.spec, crate::Link::Child(_)) {
            return None;
        }
        let (total, available) = memory::system()?;
        let need = memory::need_for(&spec.path);
        (!memory::room_after_load(total, available, need))
            .then(|| memory::refusal(total, available, need))
    }

    /// Answers a job and writes its line to `engine.log`.
    pub(super) fn finish(&mut self, job: u64, outcome: JobOutcome, timings: Option<(u64, u64)>) {
        if self
            .remote_upload
            .as_ref()
            .is_some_and(|upload| upload.job == job)
        {
            self.remote_upload = None;
        }
        let Some(inflight) = self.inflight.remove(&job) else {
            return;
        };
        // The user asked to stop this job, so a result that raced the cancel is dropped.
        let outcome =
            if inflight.cancel_deadline.is_some() && matches!(outcome, JobOutcome::Done(_)) {
                JobOutcome::Cancelled
            } else {
                outcome
            };
        self.log_job(job, &inflight, &outcome, timings);
        self.shared
            .update(|status| status.last_used = Some(Instant::now()));
        let _ = inflight.reply.send(outcome);
    }

    fn log_job(
        &self,
        job: u64,
        inflight: &Inflight,
        outcome: &JobOutcome,
        timings: Option<(u64, u64)>,
    ) {
        let (code, level) = match outcome {
            JobOutcome::Done(_) => ("OK", Level::Info),
            JobOutcome::Cancelled => ("CANCELLED", Level::Info),
            JobOutcome::Failed(failure) => (failure.code.as_str(), Level::Warn),
        };
        let (audio, decode) = timings.map_or_else(
            || ("-".to_owned(), "-".to_owned()),
            |(audio, decode)| (audio.to_string(), decode.to_string()),
        );
        self.log.write(
            level,
            "JOB",
            &format!(
                "job={job} model={} threads={} gpu={} audio_ms={audio} decode_ms={decode} total_ms={} code={code}",
                inflight.model,
                inflight.threads,
                on_off(self.gpu),
                inflight.sent.elapsed().as_millis()
            ),
        );
    }
}

fn failure_from(code: String, params: &hushpen_core::protocol::Params) -> Failure {
    let (detail, reason) = hushpen_core::protocol::error_texts(params);
    Failure {
        code,
        detail,
        reason,
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}
