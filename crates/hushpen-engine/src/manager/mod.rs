//! The supervisor thread. It owns the child process and every deadline: restart delays, the
//! ping watchdog, and the cancel grace. All writes to the child's stdin happen here, so frames
//! never interleave, and every request reaches a reply or a failure, whatever the child does.

mod commands;
mod deadlines;
mod events;
mod process;

#[cfg(test)]
mod tests;

use crate::backoff::Backoff;
use crate::client::{
    Cmd, EngineState, Failure, JobOutcome, LoadSpec, Loaded, ProgressSink, Shared, Timing, Work,
};
use crate::engine_log::EngineLog;
use hushpen_core::protocol::Event;
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::process::Child;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

pub(crate) enum Msg {
    AudioReady,
    Cmd(Cmd),
    Child { generation: u64, event: ChildEvent },
}

pub(crate) enum ChildEvent {
    Event(Event),
    /// The child's output ended or held something that is not a frame.
    Closed(String),
}

pub(crate) struct Setup {
    pub parked: bool,
    pub spec: crate::Link,
    pub timing: Timing,
    pub log: Arc<EngineLog>,
    pub shared: Arc<Shared>,
    pub sender: Sender<Msg>,
    pub receiver: Receiver<Msg>,
}

pub(crate) fn spawn(setup: Setup) -> JoinHandle<()> {
    thread::Builder::new()
        .name("engine-supervisor".into())
        .spawn(move || Manager::new(setup).run())
        .unwrap_or_else(|error| panic!("could not start the supervisor thread: {error}"))
}

/// How the next start is timed after the child went down.
#[derive(Clone, Copy, PartialEq)]
enum Restart {
    /// After the backoff delay: the child crashed or hung.
    Backoff,
    /// At once: a cancel killed a child that would not settle.
    Now,
}

struct Running {
    child: Option<Child>,
    stdin: Box<dyn Write + Send>,
    spawned: Instant,
    start: crate::gpu_pick::Start,
    ready: bool,
    last_pong: Instant,
    next_ping: Instant,
}

struct LoadEntry {
    spec: LoadSpec,
    auto_language: bool,
    sent: Instant,
    discarded: bool,
    /// `None` for the reload after a restart, which nobody waits for.
    reply: Option<Sender<Result<Loaded, Failure>>>,
}

struct Pending {
    job: u64,
    /// Preserve the order of jobs and model changes across a GPU failure.
    retry_sent: Option<Instant>,
    work: Work,
    progress: Option<ProgressSink>,
    reply: Sender<JobOutcome>,
    deadline: Instant,
}

struct Inflight {
    /// Keep the path and options so a failed GPU job can restart from the beginning.
    work: Work,
    reply: Sender<JobOutcome>,
    progress: Option<ProgressSink>,
    sent: Instant,
    gpu_budget: Option<std::time::Duration>,
    cancel_deadline: Option<Instant>,
    model: String,
    threads: usize,
}

struct Manager {
    remote_upload: Option<crate::link::LiveUpload>,
    spec: crate::Link,
    timing: Timing,
    log: Arc<EngineLog>,
    shared: Arc<Shared>,
    sender: Sender<Msg>,
    receiver: Receiver<Msg>,
    backoff: Backoff,
    /// Counts child generations so a late message of a dead child is ignored.
    generation: u64,
    running: Option<Running>,
    next_start: Option<Instant>,
    /// A write failed. The reason is acted on after the message that caused it.
    broken: Option<String>,
    /// The last model the engine confirmed. It is loaded again after a restart.
    current: Option<LoadSpec>,
    current_auto_language: bool,
    /// Loads written to the child and not answered yet.
    sent_loads: VecDeque<LoadEntry>,
    /// Loads asked for while the child was down.
    unsent_loads: VecDeque<LoadEntry>,
    pending: VecDeque<Pending>,
    inflight: HashMap<u64, Inflight>,
    model: Option<String>,
    gpu: bool,
    restarts: u32,
    /// A picked GPU failed. Stay on the CPU until the device changes.
    cpu_only: bool,
    /// The model thread is serial. Pongs come from a different thread.
    model_progress: Instant,
    /// Why the restart reload of `current` waits, until a load or an unload.
    held_back: Option<String>,
    stopped: bool,
    parked: bool,
}

impl Manager {
    // A late device result only justifies restarting an idle worker if the model
    // can use it. Check again before a new load so switching packs never pins
    // the next model to the early worker's CPU.
    fn should_move_to_gpu(&self, next: Option<&LoadSpec>) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| r.ready && r.start == crate::gpu_pick::Start::Early)
            && self.sent_loads.is_empty()
            && self.inflight.is_empty()
            && self.pending.is_empty()
            && next
                .or(self.current.as_ref())
                .is_none_or(|spec| spec.gpu && !crate::tiny_asr::is_tiny_asr(&spec.path))
    }

    fn new(setup: Setup) -> Self {
        let backoff = Backoff::new(setup.timing.backoff.clone(), setup.timing.healthy_after);
        Self {
            remote_upload: None,
            spec: setup.spec,
            timing: setup.timing,
            log: setup.log,
            shared: setup.shared,
            sender: setup.sender,
            receiver: setup.receiver,
            backoff,
            generation: 0,
            running: None,
            next_start: None,
            broken: None,
            current: None,
            current_auto_language: false,
            sent_loads: VecDeque::new(),
            unsent_loads: VecDeque::new(),
            pending: VecDeque::new(),
            inflight: HashMap::new(),
            model: None,
            gpu: false,
            restarts: 0,
            cpu_only: false,
            model_progress: Instant::now(),
            held_back: None,
            stopped: setup.parked,
            parked: setup.parked,
        }
    }

    fn run(mut self) {
        if self.parked {
            self.publish();
        } else {
            self.start_child();
        }
        loop {
            let due = self.next_wakeup();
            let message = match due {
                Some(at) => self
                    .receiver
                    .recv_timeout(at.saturating_duration_since(Instant::now())),
                None => self
                    .receiver
                    .recv()
                    .map_err(|_| RecvTimeoutError::Disconnected),
            };
            match message {
                Ok(Msg::Cmd(Cmd::Shutdown)) | Err(RecvTimeoutError::Disconnected) => {
                    self.stop();
                    return;
                }
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.parked && !self.stopped && self.inflight.is_empty() && self.pending.is_empty() {
                self.generation += 1;
                self.next_start = None;
                self.current = None;
                self.held_back = None;
                self.gpu = false;
                self.broken = None;
                self.stop();
            } else {
                self.tick(due);
            }
        }
    }

    fn handle(&mut self, message: Msg) {
        if self.idle_without_ping()
            && let Some(running) = self.running.as_mut()
        {
            running.last_pong = Instant::now();
            running.next_ping = running.last_pong;
        }
        match message {
            Msg::Cmd(command) => self.command(command),
            Msg::Child { generation, event } if generation == self.generation => match event {
                ChildEvent::Event(event) => self.event(event),
                ChildEvent::Closed(reason) => self.down(&reason, Restart::Backoff),
            },
            Msg::Child { .. } | Msg::AudioReady => {}
        }
    }

    fn idle_without_ping(&self) -> bool {
        matches!(
            self.spec,
            crate::Link::InProcess(_) | crate::Link::Remote(_)
        ) && self.sent_loads.is_empty()
            && self.inflight.is_empty()
    }

    fn publish(&self) {
        let state = if self.stopped {
            EngineState::Stopped
        } else {
            match &self.running {
                None => EngineState::Backoff,
                Some(running) if !running.ready => EngineState::Starting,
                Some(_) if !self.sent_loads.is_empty() => EngineState::Loading,
                Some(_) => EngineState::Ready,
            }
        };
        let pid = self
            .running
            .as_ref()
            .and_then(|running| running.child.as_ref().map(Child::id));
        self.shared.update(|status| {
            status.pid = pid;
            status.state = state;
            status.model = self.model.clone();
            status.gpu = self.gpu;
            status.restarts = self.restarts;
            status.held_back = self.held_back.clone();
            status.idle = self
                .current
                .as_ref()
                .map_or(hushpen_core::idle::Idle::KEEP, |spec| spec.idle);
        });
    }
}
