//! Commands from the app: load a model, start a job, cancel a job.

use super::{Inflight, LoadEntry, Manager, Pending};
use crate::client::{Cmd, Failure, JobOutcome, ProgressSink, Work};
use crate::engine_log::Level;
use crate::server::model_name;
use hushpen_core::protocol::Request;
use std::sync::mpsc::Sender;
use std::time::Instant;

impl Manager {
    pub(super) fn command(&mut self, command: Cmd) {
        if self.parked && matches!(command, Cmd::Load { .. }) {
            self.parked = false;
            if self.stopped {
                self.stopped = false;
                self.start_child();
            }
        }
        if self.stopped || self.parked {
            let failure = Failure::new(
                hushpen_core::error::ENGINE_UNAVAILABLE,
                if self.parked {
                    "local speech is disabled"
                } else {
                    "the paired device closed the connection"
                },
            );
            match command {
                Cmd::Load { reply, .. } => {
                    let _ = reply.send(Err(failure));
                    return;
                }
                Cmd::Transcribe { reply, .. } => {
                    let _ = reply.send(JobOutcome::Failed(failure));
                    return;
                }
                _ => {}
            }
        }
        match command {
            Cmd::Load {
                spec,
                auto_language,
                reply,
            } => {
                if self.should_move_to_gpu(Some(&spec)) && crate::gpu_pick::can_move() {
                    self.down("the GPU is measured", super::Restart::Now);
                }
                let entry = LoadEntry {
                    spec,
                    auto_language,
                    sent: Instant::now(),
                    discarded: false,
                    reply: Some(reply),
                };
                if self.is_ready() {
                    self.send_load(entry);
                } else {
                    self.unsent_loads.push_back(entry);
                    self.publish();
                }
            }
            Cmd::Transcribe {
                job,
                work,
                progress,
                reply,
            } => {
                if self.is_ready() {
                    self.send_job(job, work, progress, reply);
                } else {
                    self.pending.push_back(Pending {
                        job,
                        retry_sent: None,
                        work,
                        progress,
                        reply,
                        deadline: Instant::now() + self.timing.submit_wait,
                    });
                }
            }
            Cmd::FinishLive { job } => {
                if let Some(upload) = self
                    .remote_upload
                    .as_mut()
                    .filter(|upload| upload.job == job)
                {
                    upload.closed = true;
                } else if let Some(pending) =
                    self.pending.iter_mut().find(|pending| pending.job == job)
                {
                    if let Work::Live { finished, .. } = &mut pending.work {
                        *finished = true;
                    }
                } else if let Some(inflight) = self.inflight.get_mut(&job)
                    && let Work::Live { finished, .. } = &mut inflight.work
                    && !*finished
                {
                    *finished = true;
                    if self
                        .running
                        .as_ref()
                        .is_some_and(|r| r.start == crate::gpu_pick::Start::Picked)
                    {
                        inflight.gpu_budget = super::deadlines::decode_budget(&inflight.work);
                        self.model_progress = Instant::now();
                    }
                    self.write(&Request::FinishLive { job });
                }
            }
            Cmd::Cancel { job } => self.cancel(job),
            Cmd::Unload => {
                self.write(&Request::Unload);
                let failure = Failure::new(
                    hushpen_core::error::ENGINE_UNAVAILABLE,
                    "the model load was cancelled by unload",
                );
                for entry in self.unsent_loads.drain(..) {
                    if let Some(reply) = entry.reply {
                        let _ = reply.send(Err(failure.clone()));
                    }
                }
                for entry in &mut self.sent_loads {
                    entry.discarded = true;
                    if let Some(reply) = entry.reply.take() {
                        let _ = reply.send(Err(failure.clone()));
                    }
                }
                self.model = None;
                self.gpu = false;
                self.current = None;
                self.held_back = None;
                self.publish();
            }
            Cmd::AbortLoad => {
                let failure = Failure::new(
                    hushpen_core::error::ENGINE_UNAVAILABLE,
                    "the model load was cancelled",
                );
                let running = !self.sent_loads.is_empty();
                for entry in self.unsent_loads.drain(..).chain(self.sent_loads.drain(..)) {
                    if let Some(reply) = entry.reply {
                        let _ = reply.send(Err(failure.clone()));
                    }
                }
                // The child loads in one blocking call, so only a kill stops it. The restart
                // loads `current`, the model it had before.
                if running {
                    self.down("load cancelled", super::Restart::Now);
                } else {
                    self.publish();
                }
            }
            Cmd::Restart if !self.spec.is_remote() => {
                self.current = None;
                self.held_back = None;
                self.cpu_only = false;
                self.down("device changed", super::Restart::Now);
            }
            Cmd::Park if matches!(self.spec, crate::Link::Child(_)) => self.parked = true,
            Cmd::Park | Cmd::Restart | Cmd::Shutdown => {}
        }
    }

    fn cancel(&mut self, job: u64) {
        if let Some(position) = self.pending.iter().position(|p| p.job == job)
            && let Some(pending) = self.pending.remove(position)
        {
            let _ = pending.reply.send(JobOutcome::Cancelled);
            self.log.write(
                Level::Info,
                "JOB",
                &format!("job={job} model=- threads=- code=CANCELLED queued"),
            );
            return;
        }
        let grace = self.timing.cancel_grace;
        let Some(inflight) = self.inflight.get_mut(&job) else {
            return;
        };
        if inflight.cancel_deadline.is_none() {
            inflight.cancel_deadline = Some(Instant::now() + grace);
            self.write(&Request::Cancel { job });
        }
    }

    pub(super) fn send_load(&mut self, mut entry: LoadEntry) {
        let request = Request::LoadModel {
            auto_language: entry.auto_language,
            path: entry.spec.path.to_string_lossy().into_owned(),
            gpu: entry.spec.gpu,
            threads: u32::try_from(entry.spec.threads).unwrap_or(u32::MAX),
            idle_secs: entry.spec.idle.secs,
            idle_action: entry.spec.idle.action,
        };
        entry.sent = Instant::now();
        self.sent_loads.push_back(entry);
        self.write(&request);
        self.publish();
    }

    pub(super) fn send_job(
        &mut self,
        job: u64,
        work: Work,
        progress: Option<ProgressSink>,
        reply: Sender<JobOutcome>,
    ) {
        if self.spec.is_remote()
            && let Work::Live { spec, finished, .. } = &work
        {
            let upload = if self.remote_upload.is_some() || !self.shared.lock().remote_live {
                Err(std::io::Error::other(
                    "paired worker is busy or does not support live audio",
                ))
            } else {
                crate::link::LiveUpload::open(job, &spec.wav_path, *finished)
            };
            match upload {
                Ok(mut upload) => {
                    if !finished {
                        let sender = self.sender.clone();
                        upload.watcher = crate::link::watch_audio(&spec.wav_path, move || {
                            let _ = sender.send(super::Msg::AudioReady);
                        })
                        .inspect_err(|error| {
                            let text = format!("live audio is sent every 25 ms: {error}");
                            self.log.write(Level::Warn, "NO_FILE_WATCH", &text);
                        })
                        .ok();
                    }
                    self.remote_upload = Some(upload);
                }
                Err(error) => {
                    let _ = reply.send(JobOutcome::Failed(Failure::new(
                        hushpen_core::error::ENGINE_UNAVAILABLE,
                        error.to_string(),
                    )));
                    return;
                }
            }
        }
        let (model, threads) = self
            .sent_loads
            .back()
            .map(|entry| &entry.spec)
            .or(self.current.as_ref())
            .map_or_else(
                || ("-".to_owned(), 0),
                |load| (model_name(&load.path), load.threads),
            );
        let request = match &work {
            Work::Wav(spec) => Request::Transcribe {
                job,
                wav_path: spec.wav_path.to_string_lossy().into_owned(),
                language: spec.language.clone(),
                prompt: spec.prompt.clone(),
            },
            Work::Live { spec, .. } => Request::StartLive {
                job,
                wav_path: spec.wav_path.to_string_lossy().into_owned(),
                language: spec.language.clone(),
                prompt: spec.prompt.clone(),
            },
            Work::Import(spec) => Request::ImportFile {
                job,
                path: spec.path.to_string_lossy().into_owned(),
                language: spec.language.clone(),
                prompt: spec.prompt.clone(),
                translate: spec.translate,
            },
        };
        self.write(&request);
        if !self.spec.is_remote() && matches!(work, Work::Live { finished: true, .. }) {
            self.write(&Request::FinishLive { job });
        }
        let gpu_budget = self
            .running
            .as_ref()
            .filter(|r| r.start == crate::gpu_pick::Start::Picked)
            .and_then(|_| super::deadlines::decode_budget(&work));
        self.inflight.insert(
            job,
            Inflight {
                gpu_budget,
                reply,
                work,
                progress,
                sent: Instant::now(),
                cancel_deadline: None,
                model,
                threads,
            },
        );
    }
}
