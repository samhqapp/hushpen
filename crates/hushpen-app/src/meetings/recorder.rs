//! The two tracks of a recording. Tests put their own behind [`Recorder`].

use crate::controller::monotonic_ms;
use hushpen_audio::{Capture, CaptureError, CaptureEvent, EventSink, Finished};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// A level over this is somebody talking: about -40 dBFS.
const SPEECH_LEVEL: f32 = 0.33;
/// How long the last word counts.
const SPEECH_MS: u64 = 2_000;

/// What the tracks heard, written by their threads.
pub struct Heard {
    /// When the microphone last sent anything, and when anybody last talked.
    microphone: AtomicU64,
    speech: AtomicU64,
    /// The computer's track had any sound at all.
    computer: AtomicBool,
}

impl Default for Heard {
    fn default() -> Self {
        Self {
            microphone: AtomicU64::new(monotonic_ms()),
            speech: AtomicU64::new(0),
            computer: AtomicBool::new(false),
        }
    }
}

impl Heard {
    pub(super) fn microphone(&self) -> u64 {
        self.microphone.load(Ordering::Relaxed)
    }

    pub(super) fn speech(&self) -> bool {
        let last = self.speech.load(Ordering::Relaxed);
        last > 0 && monotonic_ms().saturating_sub(last) < SPEECH_MS
    }

    pub(super) fn computer(&self) -> bool {
        self.computer.load(Ordering::Relaxed)
    }

    pub(super) fn sink(self: &Arc<Self>, microphone: bool) -> EventSink {
        let heard = Arc::clone(self);
        Arc::new(move |event| match event {
            CaptureEvent::Level(level) => {
                let now = monotonic_ms();
                if microphone {
                    heard.microphone.store(now, Ordering::Relaxed);
                } else if level > 0.0 {
                    heard.computer.store(true, Ordering::Relaxed);
                }
                if level > SPEECH_LEVEL {
                    heard.speech.store(now, Ordering::Relaxed);
                }
            }
            // The meeting opens a microphone that sends nothing again.
            CaptureEvent::StartFailed(error) | CaptureEvent::Error(error) => log::warn!("{error}"),
            CaptureEvent::Started => {}
        })
    }
}

/// What to record.
pub struct Wanted {
    pub device: String,
    /// The program whose sound is the other side. `None` records all sound of the computer.
    pub process: Option<u32>,
    pub you: PathBuf,
    /// `None` where the system has no way to record its sound.
    pub them: Option<PathBuf>,
    pub heard: Arc<Heard>,
    /// Set when the recording ends while the tracks still open. The microphone records already,
    /// so the recorder then returns at once.
    pub stop: Arc<AtomicBool>,
}

/// Opens the tracks. It can take a moment, so it runs off the main thread.
pub type Recorder = Arc<dyn Fn(Wanted) -> Result<Tracks, CaptureError> + Send + Sync>;

pub trait Track: Send {
    fn stop(self: Box<Self>) -> Result<Finished, CaptureError>;
    fn reopen(&mut self, _device: &str) -> Result<(), CaptureError> {
        Ok(())
    }
}

pub struct Tracks {
    pub you: Box<dyn Track>,
    pub them: Option<Box<dyn Track>>,
}

impl Tracks {
    /// Closes both files and returns the length of the longer one. One good track is enough.
    pub(super) fn stop(self) -> Result<u64, CaptureError> {
        let you = self.you.stop().map(|done| done.duration_ms);
        let them = self.them.map(|track| track.stop());
        match (you, them) {
            (Ok(you), Some(Ok(them))) => Ok(you.max(them.duration_ms)),
            (Err(error), Some(Ok(them))) => {
                log::warn!("{error}");
                Ok(them.duration_ms)
            }
            (you, them) => {
                if let Some(Err(error)) = them {
                    log::warn!("{error}");
                }
                you
            }
        }
    }
}

struct Recording {
    capture: Capture,
    sink: EventSink,
}

impl Track for Recording {
    fn stop(self: Box<Self>) -> Result<Finished, CaptureError> {
        self.capture.stop()
    }

    fn reopen(&mut self, device: &str) -> Result<(), CaptureError> {
        self.capture.switch_microphone(device, &self.sink)
    }
}

/// The microphone and the sound of the computer.
pub fn system_recorder() -> Recorder {
    Arc::new(|wanted| {
        let sink = wanted.heard.sink(true);
        let capture = Capture::start(&wanted.device, wanted.you, Arc::clone(&sink))?;
        let you = Box::new(Recording { capture, sink });
        // Without the sound of the computer the user's own side is still worth keeping.
        let them = wanted.them.and_then(|path| {
            let sink = wanted.heard.sink(false);
            match Capture::start_system(wanted.process, path, Arc::clone(&sink), &wanted.stop) {
                Ok((capture, scope)) => {
                    log::info!("a meeting records the sound of {}", scope.key());
                    Some(Box::new(Recording { capture, sink }) as Box<dyn Track>)
                }
                Err(error) => {
                    log::warn!("{error}");
                    None
                }
            }
        });
        Ok(Tracks { you, them })
    })
}
