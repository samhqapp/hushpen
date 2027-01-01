//! Eager dictation for models without their own live decoder (Cohere, Parakeet, Whisper).
//!
//! While the user talks, the recording is cut in pauses and each finished part is transcribed
//! at once, one after another on the same engine. At stop only the last part is left, so the
//! wait after speaking depends on the last sentence, not on the whole recording.
//!
//! A cut needs speech first, then a pause the bundled Silero model hears as quiet for 600 ms
//! (300 ms once the part is 20 s long), and a part of at least 5 s. The cut goes at the
//! quietest 20 ms in the middle of that pause, so no word is split and no audio overlaps:
//! every sample is in exactly one part. The parts' texts join with a space, in spoken order.
//! A part with seconds of speech that no word covers is decoded again with the part before it
//! (see `add_part`).
//!
//! Whisper reads audio in 30 s blocks and pads a shorter part to a full block, so its parts are
//! at least [`WHISPER_PART`]. A model that reads slower than real time in this dictation stops
//! cutting. When a part fills a decoder window without a cut, the windowed decoder streams
//! the rest directly, including its normal overlap across words.

use std::ops::Range;
use std::time::Duration;

use crate::asr::{CancelFlag, EngineError, PcmSource, SliceSource, TranscribeOptions, Transcript};

const RATE: usize = 16_000;
/// One Silero frame, 32 ms.
const FRAME: usize = 512;
const PAUSE_MS: usize = 600;
const LONG_PART_PAUSE_MS: usize = 300;
pub(crate) const MIN_PART: usize = 5 * RATE;
/// Cut at the next pause after this, so a part about fills one 30 s Whisper block once the
/// Whisper VAD drops its pauses.
pub(crate) const WHISPER_PART: usize = 27 * RATE;
const LONG_PART: usize = 20 * RATE;
/// The detector looks at the last 2.5 s every 0.5 s. Its first 0.5 s only warms the model up:
/// Silero starts each call from a fresh state, so its first frames read as quiet.
const WINDOW: usize = 5 * RATE / 2;
const WARM_UP: usize = RATE / 2;
const STEP: usize = RATE / 2;
/// The cut looks for the quietest 20 ms.
const QUIET: usize = RATE / 50;
/// This much speech with no word on it, or within [`NEAR_WORD_MS`] of one, means the model
/// dropped words.
const LOST: usize = 3 * RATE / 2;
const NEAR_WORD_MS: u64 = 500;
/// A retry decodes at most this much, so retries that follow each other never grow into
/// decoding the whole recording again and again.
const RETRY_MAX: usize = 2 * LONG_PART;

/// Speech probabilities, one per whole 32 ms frame of the samples it is given.
pub(crate) type Detector<'a> = dyn FnMut(&[f32]) -> Option<Vec<f32>> + 'a;
/// Transcribes one part.
pub(crate) type Decode<'a> =
    dyn FnMut(&mut dyn PcmSource, &TranscribeOptions) -> Result<Transcript, EngineError> + 'a;

/// The first pause long enough to cut in, as a sample range of the recording. `probs` start at
/// sample `from`; frames before `warm_up` are not judged. `speech_end` is where the latest
/// speech heard so far ends: a quiet frame counts only after it, and this moves it along.
fn pause(
    probs: &[f32],
    from: usize,
    warm_up: usize,
    speech_end: &mut Option<usize>,
    pause_ms: usize,
) -> Option<Range<usize>> {
    let need = (pause_ms * RATE).div_ceil(1000 * FRAME);
    let mut quiet_from = None;
    for (frame, &p) in probs.iter().enumerate().skip(warm_up.div_ceil(FRAME)) {
        let at = from + frame * FRAME;
        if p >= 0.5 {
            *speech_end = Some(speech_end.map_or(at + FRAME, |end| end.max(at + FRAME)));
            quiet_from = None;
        } else if p < 0.35 && speech_end.is_some_and(|end| end <= at) {
            let quiet = *quiet_from.get_or_insert(at);
            if at + FRAME - quiet >= need * FRAME {
                return Some(quiet..at + FRAME);
            }
        } else {
            quiet_from = None;
        }
    }
    None
}

/// The quietest 20 ms in the middle half of `range`, as the sample index to cut at.
fn quietest(pcm: &[f32], range: Range<usize>) -> usize {
    let quarter = range.len() / 4;
    let (from, to) = (range.start + quarter, range.end - quarter);
    let energy = |at: usize| {
        pcm[at..(at + QUIET).min(pcm.len())]
            .iter()
            .map(|s| s * s)
            .sum::<f32>()
    };
    (from..to.saturating_sub(QUIET).max(from + 1))
        .step_by(QUIET / 4)
        .min_by(|a, b| energy(*a).total_cmp(&energy(*b)))
        .map_or(from, |at| at + QUIET / 2)
}

/// Finds the next cut in `pcm[start..]`, looking at windows that end in `checked..pcm.len()`.
/// Audio before `floor` (the last cut) is not judged again.
/// Moves `checked` and `speech_end` along; returns the cut as an index into `pcm`.
fn next_cut(
    pcm: &[f32],
    start: usize,
    floor: usize,
    checked: &mut usize,
    speech_end: &mut Option<usize>,
    min_part: usize,
    detect: &mut Detector,
) -> Option<usize> {
    while *checked + STEP <= pcm.len() {
        *checked += STEP;
        let end = *checked;
        if end - start < min_part {
            continue;
        }
        let from = end.saturating_sub(WINDOW).max(start);
        let mut probs = detect(&pcm[from..end])?;
        // Only whole frames: a part-filled last frame has no reliable probability.
        probs.truncate((end - from) / FRAME);
        let warm_up = if from == start { 0 } else { WARM_UP }.max(floor.saturating_sub(from));
        let pause_ms = if end - start >= LONG_PART {
            LONG_PART_PAUSE_MS
        } else {
            PAUSE_MS
        };
        if let Some(quiet) = pause(&probs, from, warm_up, speech_end, pause_ms) {
            let cut = quietest(pcm, quiet);
            if cut - start >= min_part {
                *speech_end = None;
                *checked = cut;
                return Some(cut);
            }
        }
    }
    None
}

fn joined_text(parts: &[(usize, Transcript)]) -> String {
    let mut text = String::with_capacity(parts.iter().map(|(_, part)| part.text.len() + 1).sum());
    for (_, part) in parts {
        let words = part.text.trim();
        if !words.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(words);
        }
    }
    text
}

/// Only the final transcript needs recording-relative segment times.
fn join(parts: Vec<(usize, Transcript)>) -> Transcript {
    let text = joined_text(&parts);
    let mut segments = Vec::new();
    let mut language = None;
    for (at, part) in parts {
        let offset = at as u64 * 1000 / RATE as u64;
        if part.language != "und" {
            language.get_or_insert(part.language);
        }
        segments.extend(part.segments.into_iter().map(|mut segment| {
            segment.start_ms += offset;
            segment.end_ms += offset;
            segment
        }));
    }
    Transcript {
        text,
        segments,
        language: language.unwrap_or_else(|| "und".into()),
    }
}

/// Letters in a text, spaces not counted.
fn letters(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

/// Samples of speech the detector hears in `pcm` with no word of `part` near it.
fn unread(pcm: &[f32], part: Option<&Transcript>, detect: &mut Detector) -> usize {
    let words: Vec<_> = part
        .map_or(&[][..], |part| &part.segments)
        .iter()
        .filter(|word| !word.text.trim().is_empty())
        .collect();
    let heard = |(frame, &p): (usize, &f32)| {
        let ms = (frame * FRAME * 1000 / RATE) as u64;
        p >= 0.5
            && !words
                .iter()
                .any(|w| w.start_ms <= ms + NEAR_WORD_MS && ms <= w.end_ms + NEAR_WORD_MS)
    };
    detect(pcm).map_or(0, |probs| {
        probs.iter().enumerate().filter(|&f| heard(f)).count()
    }) * FRAME
}

/// Decodes from recording sample `start` to the end of `pcm`, which begins at `base`.
/// A part with [`LOST`] of speech that no word covers is decoded again together
/// with the part before it, and the longer text wins: Parakeet
/// reads some parts as empty, or drops their last sentence, and reads the same audio fine with
/// the part before it as lead-in. Returns false when such a part has no part before it; its
/// audio then goes again with the next part.
fn add_part(
    pcm: &[f32],
    base: usize,
    start: usize,
    parts: &mut Vec<(usize, Transcript)>,
    options: &TranscribeOptions,
    detect: &mut Detector,
    decode: &mut Decode,
) -> Result<bool, EngineError> {
    let mut read = |from: usize| match decode(&mut SliceSource::new(&pcm[from - base..]), options) {
        Ok(part) => Ok(Some(part)),
        Err(EngineError::NoAudio) => Ok(None),
        Err(error) => Err(error),
    };
    let part = read(start)?;
    let before = parts.last().map_or(start, |(at, _)| *at);
    if base + pcm.len() - before > RETRY_MAX
        || unread(&pcm[start - base..], part.as_ref(), detect) < LOST
    {
        parts.extend(part.map(|part| (start, part)));
        return Ok(true);
    }
    let Some((before, kept)) = parts.pop() else {
        return Ok(false);
    };
    match read(before)? {
        Some(both)
            if letters(&both.text)
                > letters(&kept.text) + part.as_ref().map_or(0, |part| letters(&part.text)) =>
        {
            parts.push((before, both));
        }
        _ => {
            parts.push((before, kept));
            parts.extend(part.map(|part| (start, part)));
        }
    }
    Ok(true)
}

/// Follows a growing recording, transcribes each finished part while the user still talks,
/// and returns the whole text once the recording closes. With no cut (a short dictation, or no
/// detector) this is the same single transcription as before. Parts are at least `min_part`
/// long; `clock` is the time since any fixed point, to tell how fast the model reads.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transcribe(
    source: &mut dyn PcmSource,
    options: &TranscribeOptions,
    cancel: &CancelFlag,
    partial: &mut dyn FnMut(&str),
    detect: &mut Detector,
    decode: &mut Decode,
    prepare: &mut dyn FnMut(&[f32]),
    min_part: usize,
    clock: &dyn Fn() -> Duration,
) -> Result<Transcript, EngineError> {
    let mut pcm = Vec::new();
    // Cut detection indexes the buffer. Segment times and the speed check use recording time.
    let mut base = 0;
    let mut parts: Vec<(usize, Transcript)> = Vec::new();
    let (mut start, mut floor, mut checked, mut speech_end) = (0, 0, 0, None);
    let (mut busy, mut slow) = (Duration::ZERO, false);
    let mut options = options.clone();
    loop {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let more = source.read(&mut pcm)?;
        while more
            && !slow
            && let Some(cut) = next_cut(
                &pcm,
                start,
                floor,
                &mut checked,
                &mut speech_end,
                min_part,
                detect,
            )
        {
            floor = cut;
            let began = clock();
            let added = add_part(
                &pcm[..cut],
                base,
                base + start,
                &mut parts,
                &options,
                detect,
                decode,
            )?;
            busy += clock().saturating_sub(began);
            // Stop cutting when the model falls behind the speaker.
            slow = busy > Duration::from_secs_f64((base + cut) as f64 / RATE as f64);
            // A first part with no words keeps its audio for the next part, which must end in
            // a later pause, so no words are lost.
            if !added {
                continue;
            }
            start = cut;
            // Only the last decoded part can be retried with the next one.
            if let Some(&(previous, _)) = parts.last() {
                let discard = if base + cut - previous > RETRY_MAX {
                    cut
                } else {
                    previous - base
                };
                pcm.drain(..discard);
                base += discard;
                start -= discard;
                checked -= discard;
                floor -= discard;
            }
            // Later parts keep the language the first one heard, so Auto does not flip.
            let auto = options
                .language
                .as_deref()
                .is_none_or(|code| code.starts_with(hushpen_core::language::AUTO));
            if let Some((_, part)) = parts.last()
                && auto
                && part.language != "und"
            {
                options.language = Some(part.language.clone());
            }
            partial(&joined_text(&parts));
        }
        if !more {
            break;
        }
        if parts.is_empty() && !slow {
            prepare(&pcm);
        }
        // Do not force a cut through speech when pauses are absent or the detector failed.
        let tail = if parts.is_empty() { 0 } else { start };
        if pcm.len() - tail >= crate::windows::WINDOW {
            let mut rest = SliceSource::new(&pcm[tail..]).then(source);
            match decode(&mut rest, &options) {
                Ok(part) => parts.push((base + tail, part)),
                Err(EngineError::NoAudio) if !parts.is_empty() => {}
                Err(error) => return Err(error),
            }
            return Ok(join(parts));
        }
    }
    if parts.is_empty() {
        return decode(&mut SliceSource::new(&pcm), &options);
    }
    if start < pcm.len() {
        add_part(
            &pcm,
            base,
            base + start,
            &mut parts,
            &options,
            detect,
            decode,
        )?;
    }
    Ok(join(parts))
}

/// The Silero model as a [`Detector`]: the file the engine was loaded with, else the bundled
/// one. `None` when it cannot load: then the decoder streams the dictation without cuts.
pub(crate) fn silero(supplied: Option<&str>) -> Option<Box<Detector<'static>>> {
    let path = match supplied {
        Some(path) => path.to_owned(),
        None => crate::vad::model_path().ok()?,
    };
    let mut params = whisper_rs::WhisperVadContextParams::default();
    params.set_n_threads(1);
    let mut vad = whisper_rs::WhisperVadContext::new(&path, params).ok()?;
    let mut leveler = crate::vad::Leveler::default();
    Some(Box::new(move |pcm: &[f32]| {
        // Lifted like the batch path's detector input, so a far or low mic still gets cuts.
        vad.detect_speech(leveler.apply(pcm)).ok()?;
        Some(vad.probabilities().to_vec())
    }))
}

#[cfg(test)]
mod tests;
