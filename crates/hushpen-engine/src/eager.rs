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
//! A part that comes back with far fewer words than its speech is decoded again with the part
//! before it (see `add_part`).

use std::ops::Range;

use crate::asr::{CancelFlag, EngineError, PcmSource, TranscribeOptions, Transcript};

const RATE: usize = 16_000;
/// One Silero frame, 32 ms.
const FRAME: usize = 512;
const PAUSE_MS: usize = 600;
const LONG_PART_PAUSE_MS: usize = 300;
const MIN_PART: usize = 5 * RATE;
const LONG_PART: usize = 20 * RATE;
/// The detector looks at the last 2.5 s every 0.5 s. Its first 0.5 s only warms the model up:
/// Silero starts each call from a fresh state, so its first frames read as quiet.
const WINDOW: usize = 5 * RATE / 2;
const WARM_UP: usize = RATE / 2;
const STEP: usize = RATE / 2;
/// The cut looks for the quietest 20 ms.
const QUIET: usize = RATE / 50;
/// A part has lost its words below one letter per 8 s of speech; speech has about 12 a second.
const LOST: usize = 8 * RATE;

/// Speech probabilities, one per whole 32 ms frame of the samples it is given.
pub(crate) type Detector<'a> = dyn FnMut(&[f32]) -> Option<Vec<f32>> + 'a;
/// Transcribes one part.
pub(crate) type Decode<'a> =
    dyn FnMut(&[f32], &TranscribeOptions) -> Result<Transcript, EngineError> + 'a;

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
    detect: &mut Detector,
) -> Option<usize> {
    while *checked + STEP <= pcm.len() {
        *checked += STEP;
        let end = *checked;
        if end - start < MIN_PART {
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
            if cut - start >= MIN_PART {
                *speech_end = None;
                *checked = cut;
                return Some(cut);
            }
        }
    }
    None
}

/// Joins the parts in spoken order. `at` is where each part starts, in samples.
fn join(parts: Vec<(usize, Transcript)>) -> Transcript {
    let mut text = String::new();
    let mut segments = Vec::new();
    let mut language = None;
    for (at, part) in parts {
        let offset = (at * 1000 / RATE) as u64;
        let words = part.text.trim();
        if !words.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(words);
        }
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

/// Decodes `pcm[start..end]` and adds it to `parts`. A part that comes back with fewer than one
/// letter per [`LOST`] samples of speech the detector hears in it is decoded again together with
/// the part before it, and the longer text wins: Parakeet gives no words for some parts that
/// start on the last words of a sentence and reads the same audio fine with the part before it
/// as lead-in. Returns false when such a part has no part before it; its audio then goes again
/// with the next part.
fn add_part(
    pcm: &[f32],
    (start, end): (usize, usize),
    parts: &mut Vec<(usize, Transcript)>,
    options: &TranscribeOptions,
    detect: &mut Detector,
    decode: &mut Decode,
) -> Result<bool, EngineError> {
    let mut read = |from: usize| match decode(&pcm[from..end], options) {
        Ok(part) => Ok(Some(part)),
        Err(EngineError::NoAudio) => Ok(None),
        Err(error) => Err(error),
    };
    let part = read(start)?;
    let found = part.as_ref().map_or(0, |part| letters(&part.text));
    let mut speech = || {
        detect(&pcm[start..end]).map_or(0, |probs| probs.iter().filter(|&&p| p >= 0.5).count())
            * FRAME
    };
    if found * LOST >= end - start || found * LOST >= speech() {
        parts.extend(part.map(|part| (start, part)));
        return Ok(true);
    }
    let Some((before, kept)) = parts.pop() else {
        return Ok(false);
    };
    match read(before)? {
        Some(both) if letters(&both.text) > letters(&kept.text) + found => {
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
/// detector) this is the same single transcription as before.
pub(crate) fn transcribe(
    source: &mut dyn PcmSource,
    options: &TranscribeOptions,
    cancel: &CancelFlag,
    partial: &mut dyn FnMut(&str),
    detect: &mut Detector,
    decode: &mut Decode,
) -> Result<Transcript, EngineError> {
    let mut pcm = Vec::new();
    let mut parts: Vec<(usize, Transcript)> = Vec::new();
    let (mut start, mut floor, mut checked, mut speech_end) = (0, 0, 0, None);
    let mut options = options.clone();
    loop {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let more = source.read(&mut pcm)?;
        while more
            && let Some(cut) = next_cut(&pcm, start, floor, &mut checked, &mut speech_end, detect)
        {
            floor = cut;
            // A first part with no words keeps its audio for the next part, which must end in
            // a later pause, so no words are lost.
            if !add_part(&pcm, (start, cut), &mut parts, &options, detect, decode)? {
                continue;
            }
            start = cut;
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
            partial(&join(parts.clone()).text);
        }
        if !more {
            break;
        }
    }
    if parts.is_empty() {
        return decode(&pcm, &options);
    }
    if start < pcm.len() {
        add_part(
            &pcm,
            (start, pcm.len()),
            &mut parts,
            &options,
            detect,
            decode,
        )?;
    }
    Ok(join(parts))
}

/// The bundled Silero model as a [`Detector`]. `None` when it cannot load (a phone bundle
/// without the resource folder): then the dictation is transcribed whole at the end.
pub(crate) fn silero() -> Option<Box<Detector<'static>>> {
    let path = crate::vad::model_path().ok()?;
    let mut params = whisper_rs::WhisperVadContextParams::default();
    params.set_n_threads(1);
    let mut vad = whisper_rs::WhisperVadContext::new(&path, params).ok()?;
    Some(Box::new(move |pcm: &[f32]| {
        // Lifted like the batch path's detector input, so a far or low mic still gets cuts.
        vad.detect_speech(&crate::vad::even_level(pcm)).ok()?;
        Some(vad.probabilities().to_vec())
    }))
}

#[cfg(test)]
mod tests;
