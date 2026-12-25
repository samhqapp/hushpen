//! The sound the computer plays, for the other side of a call.
//!
//! On Windows it comes from one program and its children, or from the whole output when Windows
//! cannot single the program out. Other systems have no source yet, and a meeting then records
//! the microphone only.

use crate::capture::{EventSink, Msg};
use crate::error::CaptureError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

#[cfg(target_os = "windows")]
#[path = "system_sound/windows.rs"]
mod platform;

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

/// Whether this system can record its own sound.
pub const fn supported() -> bool {
    cfg!(target_os = "windows")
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
            let _ = thread.join();
        }
    }
}

/// Opens the sound of `program`, or of the whole computer when there is no program or it does
/// not open.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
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
#[cfg(target_os = "windows")]
pub(crate) fn start(
    program: Option<u32>,
    tx: Sender<Msg>,
    sink: EventSink,
) -> Result<(SystemSound, Scope), CaptureError> {
    use crate::capture::CaptureEvent;
    use std::sync::mpsc;
    use std::time::Duration;

    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let (opened, answer) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("hushpen-system-sound".into())
        .spawn(move || {
            let run = || {
                let _com = platform::Com::new()?;
                let (stream, scope) = first_that_opens(program, platform::open)?;
                let _ = opened.send(Ok(scope));
                platform::run(stream, scope, &tx, &stopped)
            };
            if let Err(error) = run() {
                // Before the start the caller hears it; after it, the session does.
                if opened.send(Err(error.clone())).is_err() {
                    sink(CaptureEvent::Error(error));
                }
            }
        })?;
    let sound = SystemSound {
        stop,
        thread: Some(thread),
    };
    let scope = answer
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| CaptureError::unavailable("the computer's sound did not open"))??;
    Ok((sound, scope))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn start(
    _program: Option<u32>,
    _tx: Sender<Msg>,
    _sink: EventSink,
) -> Result<(SystemSound, Scope), CaptureError> {
    Err(CaptureError::unavailable(
        "this system does not record its own sound",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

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
