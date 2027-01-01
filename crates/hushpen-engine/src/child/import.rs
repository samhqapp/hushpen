//! One imported file, decoded while it is transcribed in 120 s windows with 10 s of overlap.
//!
//! The windows are the ones every transcription uses (`windows.rs`, applied inside
//! `AsrEngine::transcribe_stream`), so the words at a window edge are kept once and only about
//! one window of samples is held. A decoder that panics on a hostile file costs this job and not
//! the child.

use crate::asr::{AsrEngine, CancelFlag, EngineError, PcmSource, TranscribeOptions};
use hushpen_audio::decode::{DecodeError, FileDecoder};
use hushpen_audio::resample::TARGET_RATE;
use hushpen_core::error;
use hushpen_core::protocol::Event;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;

// The desktop owns the upload path and creates it in this reserved directory.
// Enforce the limit in the decoder even if duration metadata is absent or wrong.
fn agent_upload(path: &Path) -> bool {
    path.parent().is_some_and(|p| p.ends_with("cache/agents"))
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("upload_"))
}
fn check_length(agent: bool, samples: u64) -> Result<(), EngineError> {
    if agent && samples > u64::from(TARGET_RATE) * 600 {
        return Err(EngineError::Decode {
            code: "IMPORT_AGENT_LIMIT",
            text: "Agent audio is limited to ten minutes.".into(),
        });
    }
    Ok(())
}
#[cfg(test)]
#[test]
fn agents_cap_decoded_samples_even_without_a_duration() {
    let end = u64::from(TARGET_RATE) * 600;
    assert!(agent_upload(Path::new("data/cache/agents/upload_abc.wav")));
    assert!(!agent_upload(Path::new("music/upload_abc.wav")));
    assert!(check_length(true, end).is_ok());
    assert!(check_length(true, end + 1).is_err());
    assert!(check_length(false, end + 1).is_ok());
}

/// Runs one import. Every `Progress` and `Segment` event goes to `emit`; the event that ends the
/// job is returned.
pub(crate) fn run(
    engine: Option<&mut (dyn AsrEngine + 'static)>,
    job: u64,
    path: &Path,
    options: &TranscribeOptions,
    cancel: &CancelFlag,
    emit: &mut dyn FnMut(Event),
) -> Event {
    let Some(engine) = engine else {
        return Event::error(Some(job), error::ENGINE_NO_MODEL, "no model is loaded");
    };
    let mut source = match guarded(|| FileDecoder::open(path)) {
        Ok(decoder) => FileSource {
            agent: agent_upload(path),
            decoder,
            samples: 0,
        },
        Err(failure) => return failed(job, &decode_error(failure)),
    };
    if source.agent && source.decoder.duration_ms().is_some_and(|n| n > 600_000) {
        return Event::error(
            Some(job),
            "IMPORT_AGENT_LIMIT",
            "Agent audio is limited to ten minutes.",
        );
    }
    // The first report carries the length from the headers, so the app never parses the file.
    emit(Event::Progress {
        job,
        fraction: 0.0,
        audio_ms: source.decoder.duration_ms(),
    });
    let started = Instant::now();
    let transcribed = engine.transcribe_stream(&mut source, options, cancel, &mut |fraction| {
        emit(progress(job, f64::from(fraction)));
    });
    match transcribed {
        Ok(transcript) => {
            for segment in &transcript.segments {
                emit(Event::Segment {
                    job,
                    segment: segment.clone(),
                });
            }
            Event::Result {
                job,
                text: transcript.text,
                language: transcript.language,
                segments: transcript.segments,
                audio_ms: source.samples * 1000 / u64::from(TARGET_RATE),
                ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            }
        }
        Err(EngineError::Cancelled) => Event::Cancelled { job },
        Err(failure) => failed(job, &failure),
    }
}

/// The decoder of the file as the engine reads it, counting the samples it gave.
struct FileSource {
    agent: bool,
    decoder: FileDecoder,
    samples: u64,
}

impl PcmSource for FileSource {
    fn duration_ms(&self) -> Option<u64> {
        self.decoder.duration_ms()
    }

    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
        let before = out.len();
        let more = guarded(|| self.decoder.read(out)).map_err(decode_error)?;
        self.samples += (out.len() - before) as u64;
        check_length(self.agent, self.samples)?;
        Ok(more)
    }

    fn fraction_read(&self) -> f32 {
        self.decoder.fraction_read()
    }
}

/// Runs one decoder step and turns a panic into a decode failure.
fn guarded<T>(step: impl FnOnce() -> Result<T, DecodeError>) -> Result<T, DecodeError> {
    panic::catch_unwind(AssertUnwindSafe(step)).unwrap_or_else(|_| {
        Err(DecodeError::Failed(
            "The file could not be decoded.".to_owned(),
        ))
    })
}

fn decode_error(failure: DecodeError) -> EngineError {
    match failure {
        DecodeError::Unsupported(text) => EngineError::Decode {
            code: error::IMPORT_UNSUPPORTED_CODEC,
            text,
        },
        DecodeError::Failed(text) => EngineError::Decode {
            code: error::IMPORT_DECODE_FAILED,
            text,
        },
    }
}

fn failed(job: u64, failure: &EngineError) -> Event {
    Event::error(
        Some(job),
        failure.code().unwrap_or(error::ENGINE_CRASHED),
        failure.to_string(),
    )
}

fn progress(job: u64, fraction: f64) -> Event {
    Event::Progress {
        job,
        fraction: fraction.clamp(0.0, 1.0),
        audio_ms: None,
    }
}
