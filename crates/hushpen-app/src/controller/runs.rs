//! What the controller keeps for each session until its row is saved. Sessions overlap: a new
//! one listens while older ones still transcribe, clean, or insert, so each keeps its own audio,
//! cancel tokens, and what its steps learned.

use super::{CancelToken, Controller, history};
use crate::ai_cleanup;
use crate::mic::Detached;
use hushpen_store::history::Segment;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) struct Speech {
    pub started: Instant,
    pub remote_wall: OnceLock<Duration>,
    real: AtomicU32,
    shown: AtomicU32,
    share: f32,
}

impl Speech {
    pub fn new(started: Instant, cleanup: bool) -> Self {
        Self {
            started,
            remote_wall: OnceLock::new(),
            real: AtomicU32::default(),
            shown: AtomicU32::default(),
            share: if cleanup { 0.75 } else { 1.0 },
        }
    }

    pub fn report(&self, fraction: f32) {
        if fraction > 0.0 {
            self.real
                .fetch_max(fraction.min(1.0).to_bits(), Ordering::Relaxed);
        }
    }

    pub(super) fn fraction(&self, clip_ms: i64) -> f32 {
        let real = f32::from_bits(self.real.load(Ordering::Relaxed));
        let fraction = if real > 0.0 {
            real
        } else {
            let elapsed = self.started.elapsed().as_secs_f32();
            let estimate = (clip_ms as f32 / 10_000.0).max(0.5);
            0.9 * elapsed / (elapsed + estimate)
        };
        self.share * fraction
    }
}

#[derive(Default)]
pub(super) struct Run {
    pub cleanup_progress: Option<Arc<ai_cleanup::Progress>>,
    /// The session audio: the live file while listening, the finished file after.
    pub wav: Option<PathBuf>,
    /// The microphone session that still has to finish the WAV. The transcription does that
    /// on its worker thread before it reads the file.
    pub stopping: Option<Detached>,
    pub live: Option<Live>,
    pub draft: Option<super::live::Draft>,
    pub writer: Option<super::live::Writer>,
    /// Only this suffix may reach the clipboard if the fallback paste lacks permission.
    pub remainder: Option<String>,
    pub partial: Option<String>,
    pub cancel: Option<Arc<CancelToken>>,
    pub ai_cancel: Option<Arc<CancelToken>>,
    /// Cleans each finished eager part while the user talks (D-64).
    pub eager: Option<Arc<ai_cleanup::eager::Eager>>,
    /// What the history row needs from the steps before the save.
    pub pending: history::Pending,
    /// Text for the notice of this session, when the failing part knows more than the code.
    pub detail: Option<String>,
    /// The text Command Mode edits, from the moment the recording stops.
    pub selection: Option<String>,
    /// The whisper prompt the transcription used.
    pub prompt: Option<String>,
    /// The session ran in Command Mode.
    pub command: bool,
    /// Whether the words become a note.
    pub note: super::notes::Part,
    /// What the worker threads of this session learned.
    pub found: Arc<Mutex<Found>>,
    /// The row is saved, or the session left none. The entry goes once no newer session needs
    /// it on screen.
    pub ended: bool,
}

pub(super) struct Live {
    pub job: crate::remote_jobs::LiveJob,
    pub model: String,
    pub language: String,
}

impl Run {
    pub(super) fn stop_writer(&mut self) {
        if let Some(writer) = self.writer.take() {
            self.draft = writer.stop();
        }
    }

    pub(super) fn cancel_draft(&mut self) {
        self.stop_writer();
        if let Some(draft) = &mut self.draft {
            draft.cancel();
        }
    }

    pub(super) fn cancel_live(&mut self) {
        if let Some(eager) = self.eager.take() {
            eager.cancel();
        }
        if self.live.take().is_some()
            && let Some(token) = self.cancel.take()
        {
            token.cancel();
        }
        self.partial = None;
    }
}

/// Written by the worker threads of one session.
#[derive(Default)]
pub(super) struct Found {
    /// The recording file is closed with its last audio.
    pub flushed_at: Option<Instant>,
    /// The final transcript arrived.
    pub speech_at: Option<Instant>,
    pub cleanup_at: Option<Instant>,
    /// Cleanup ended and the text is ready to insert.
    pub ready_at: Option<Instant>,
    pub insert_at: Option<Instant>,
    pub decode_ms: Option<u64>,
    pub remote_notice: Option<String>,
    pub duration_ms: Option<i64>,
    /// The language the engine detected.
    pub language: Option<String>,
    /// The timed pieces of the words.
    pub segments: Vec<Segment>,
    pub ai: Option<ai_cleanup::Record>,
    /// Why the recording or the transcription failed, for the notice.
    pub detail: Option<String>,
}

impl Found {
    pub fn cleaned(&mut self, record: &ai_cleanup::Record) {
        self.ready_at = Some(Instant::now());
        self.ai = Some(record.clone());
    }
}

pub(super) fn lock(found: &Mutex<Found>) -> std::sync::MutexGuard<'_, Found> {
    found
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Controller {
    pub fn work_progress(&self) -> Option<f32> {
        use hushpen_core::dictation::State;
        let run = self.runs.get(&self.machine.session())?;
        let speech = run.cancel.as_ref()?.speech.get()?;
        let fraction = match self.machine.state() {
            State::Transcribing => {
                speech.fraction(lock(&run.found).duration_ms.unwrap_or_default())
            }
            State::Cleaning => {
                let piece = run.cleanup_progress.as_ref().map_or(0.0, |p| p.fraction());
                speech.share + (1.0 - speech.share) * piece
            }
            _ => return None,
        };
        // Positive floats sort by their bits. A late first window can trail the estimate.
        let previous = speech
            .shown
            .fetch_max(fraction.to_bits(), Ordering::Relaxed);
        Some(fraction.max(f32::from_bits(previous)))
    }

    pub(super) fn start_cleanup_progress(&mut self, session: u64) -> Arc<ai_cleanup::Progress> {
        let progress = Arc::new(ai_cleanup::Progress::default());
        progress.piece(0, 1);
        self.run_of(session).cleanup_progress = Some(Arc::clone(&progress));
        self.ai_progress = Arc::clone(&progress);
        progress
    }

    pub(super) fn run_of(&mut self, session: u64) -> &mut Run {
        self.runs.entry(session).or_default()
    }

    /// Drops the entries of ended sessions, except the newest one, whose audio and words are
    /// still on screen.
    pub(super) fn prune_runs(&mut self) {
        let front = self.machine.session();
        self.runs
            .retain(|session, run| !run.ended || *session == front);
    }

    /// The message for the notice of `session`: what its steps said, or the words for the code.
    pub(super) fn take_detail(&mut self, session: u64) -> Option<String> {
        let run = self.runs.get_mut(&session)?;
        run.detail.take().or_else(|| lock(&run.found).detail.take())
    }
}
