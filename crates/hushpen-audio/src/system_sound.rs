//! The sound the computer plays, for the other side of a call.
//!
//! On Windows it comes from one program and its children, and on Linux (PipeWire or PulseAudio)
//! from the one stream a program plays; both fall back to the whole output. macOS records the whole output. On Windows
//! and macOS the whole output leaves out Hushpen's own sounds. A system that cannot do it records
//! the microphone only.

use crate::capture::{CaptureEvent, EventSink, Msg};
use crate::error::CaptureError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg_attr(target_os = "windows", path = "system_sound/windows.rs")]
#[cfg_attr(target_os = "linux", path = "system_sound/linux.rs")]
#[cfg_attr(target_os = "macos", path = "system_sound/macos.rs")]
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
mod platform;

/// The phones have no way to record their own sound.
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod platform {
    use super::*;

    pub(super) fn supported() -> bool {
        false
    }

    pub(super) fn record(
        _program: Option<u32>,
        _tx: &Sender<Msg>,
        _stop: &AtomicBool,
        _opened: &Sender<Result<Scope, CaptureError>>,
    ) -> Result<(), CaptureError> {
        Err(CaptureError::unavailable(
            "this system does not record its own sound",
        ))
    }
}

/// What a recording of the computer's sound holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// One program and the programs it started, by process id.
    Program(u32),
    /// Everything the computer plays, such as music and notifications too.
    Computer,
}

impl Scope {
    /// For the log, which gets no process ids.
    pub fn key(self) -> &'static str {
        match self {
            Self::Program(_) => "the call",
            Self::Computer => "the computer",
        }
    }
}

/// How long the sound may take to open. The first time, macOS can hold it until the user answers
/// its question, and the time until then is silence in the file.
const OPEN_WAIT: Duration = Duration::from_secs(if cfg!(target_os = "macos") { 60 } else { 5 });

/// How often the wait looks for a cancel. The microphone records until then.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// Whether this system can record its own sound.
pub fn supported() -> bool {
    platform::supported()
}

/// Runs until it is dropped.
pub(crate) struct SystemSound {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for SystemSound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            #[cfg(target_os = "windows")]
            if !platform::wait_for_exit(&thread) {
                log::warn!("Windows did not release the audio stream in time");
                return;
            }
            let _ = thread.join();
        }
    }
}

/// Opens the sound of `program`, or of the whole computer when there is no program or it does
/// not open.
#[cfg(any(target_os = "windows", test))]
fn first_that_opens<T>(
    program: Option<u32>,
    mut open: impl FnMut(Scope) -> Result<T, CaptureError>,
) -> Result<(T, Scope), CaptureError> {
    if let Some(id) = program {
        match open(Scope::Program(id)) {
            Ok(opened) => return Ok((opened, Scope::Program(id))),
            Err(error) => log::info!("recording the whole output, not one program: {error}"),
        }
    }
    Ok((open(Scope::Computer)?, Scope::Computer))
}

/// Starts to send the sound to `tx` and returns what it records.
pub(crate) fn start(
    program: Option<u32>,
    tx: Sender<Msg>,
    sink: EventSink,
    cancel: &AtomicBool,
) -> Result<(SystemSound, Scope), CaptureError> {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let (opened, answer) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("hushpen-system-sound".into())
        .spawn(move || {
            if let Err(error) = platform::record(program, &tx, &stopped, &opened) {
                // Before the start the caller hears it; after it, the session does.
                if opened.send(Err(error.clone())).is_err() {
                    sink(CaptureEvent::Error(error));
                }
            }
        })?;
    let mut sound = SystemSound {
        stop,
        thread: Some(thread),
    };
    let scope = wait(&mut sound, &answer, OPEN_WAIT, cancel)?;
    Ok((sound, scope))
}

/// Waits until the sound is open, the limit is over, or `cancel` is set. A thread that is still
/// busy then ends by itself: a join would hold the microphone's side of the recording as well.
fn wait(
    sound: &mut SystemSound,
    answer: &Receiver<Result<Scope, CaptureError>>,
    limit: Duration,
    cancel: &AtomicBool,
) -> Result<Scope, CaptureError> {
    let until = Instant::now() + limit;
    while !cancel.load(Ordering::SeqCst) {
        let left = until.saturating_duration_since(Instant::now());
        match answer.recv_timeout(left.min(CANCEL_POLL)) {
            Ok(opened) => return opened,
            Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
            Err(_) => break,
        }
    }
    sound.thread = None;
    Err(CaptureError::unavailable(
        "the computer's sound did not open",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn a_stuck_driver_cannot_hold_the_recording_open() {
        let (release, blocked) = mpsc::channel();
        let (finished, exited) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let sound = SystemSound {
            stop: Arc::clone(&stop),
            thread: Some(std::thread::spawn(move || {
                // If Drop waits forever, this timeout fails the test instead.
                let released = blocked.recv_timeout(Duration::from_secs(6)).is_ok();
                finished.send(released).unwrap();
            })),
        };
        drop(sound);
        assert!(stop.load(Ordering::SeqCst));
        release.send(()).expect("stop waited for the stuck driver");
        assert!(exited.recv_timeout(Duration::from_secs(2)).unwrap());
    }

    #[test]
    fn a_program_that_does_not_open_falls_back_to_the_whole_output() {
        let mut tried = Vec::new();
        let found = first_that_opens(Some(7), |scope| {
            tried.push(scope);
            match scope {
                Scope::Program(_) => Err(CaptureError::unavailable("no")),
                Scope::Computer => Ok("output"),
            }
        });
        assert_eq!(found.unwrap(), ("output", Scope::Computer));
        assert_eq!(tried, [Scope::Program(7), Scope::Computer]);
    }

    #[test]
    fn a_sound_that_hangs_while_it_opens_is_left_to_end_by_itself() {
        let long = Duration::from_secs(60);
        // The limit ends the wait, or a cancel does while the limit is far.
        for (limit, cancel_after) in [(Duration::from_millis(10), None), (long, Some(100))] {
            let stop = Arc::new(AtomicBool::new(false));
            let (answered, question) = mpsc::channel::<()>();
            let (_opened, answer) = mpsc::channel();
            let mut sound = SystemSound {
                stop: Arc::clone(&stop),
                thread: Some(std::thread::spawn(move || {
                    let _ = question.recv();
                })),
            };
            let cancel = Arc::new(AtomicBool::new(false));
            let started = Instant::now();
            if let Some(ms) = cancel_after {
                let cancel = Arc::clone(&cancel);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(ms));
                    cancel.store(true, Ordering::SeqCst);
                });
            }
            assert!(wait(&mut sound, &answer, limit, &cancel).is_err());
            // A join would never come back: the question is still open.
            drop(sound);
            assert!(started.elapsed() < Duration::from_secs(5));
            assert!(stop.load(Ordering::SeqCst));
            drop(answered);
        }
    }

    #[test]
    fn the_program_alone_is_enough_and_no_program_means_the_output() {
        let found = first_that_opens(Some(7), Ok).unwrap();
        assert_eq!(found, (Scope::Program(7), Scope::Program(7)));
        let found = first_that_opens(None, Ok).unwrap();
        assert_eq!(found, (Scope::Computer, Scope::Computer));
        let none = first_that_opens(Some(7), |_| {
            Err::<(), _>(CaptureError::unavailable("nothing plays"))
        });
        assert!(none.is_err());
    }
}
