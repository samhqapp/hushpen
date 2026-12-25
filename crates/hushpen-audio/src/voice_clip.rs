//! The recording a NeuTTS voice is made from, out of a microphone take or an audio file: the quiet
//! before and after the speech goes, and at most the first [`MAX_CLIP_SECS`] of speech stay. The
//! voice library evens out the level itself.
//!
//! A file comes from outside, so a panic in the decoder is caught. A recording is short, so the
//! app decodes it itself rather than through the engine child, on a worker thread: at most
//! [`READ_SECONDS`] of a file are read.

use crate::decode::{DecodeError, FileDecoder};
use hushpen_core::neutts::{MAX_CLIP_SECS, MIN_CLIP_SECS, SAMPLE_RATE};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// How much of a file is read. A longer file still gives a clip of its first speech.
const READ_SECONDS: usize = 60;
/// 20 ms frames, in which the loudness is measured.
const FRAME: usize = SAMPLE_RATE as usize / 50;
/// A frame this much quieter than the loudest one is silence.
const QUIET: f32 = 0.05;
/// A frame below this level is silence, however quiet the voice is.
const FLOOR: f32 = 0.003;
/// What stays of the quiet before and after the speech, so no sound is cut short.
const MARGIN: usize = 5 * FRAME;
/// Long speech ends in the quietest of the last frames it may have, 2 s, so no word is cut.
const LAST_FRAMES: usize = 100;

/// A clip ready to keep: mono at [`SAMPLE_RATE`].
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub samples: Vec<f32>,
    /// The speech ran longer than a clip may, so the clip keeps its start.
    pub cut: bool,
}

impl Clip {
    /// The clip of an audio file, or why there is none, in words for the user. WAV, MP3, M4A and
    /// the other formats of the import are read.
    pub fn read(path: &Path) -> Result<Self, String> {
        let read = catch_unwind(AssertUnwindSafe(|| {
            let mut decoder = FileDecoder::open_at(path, SAMPLE_RATE)?;
            let limit = READ_SECONDS * SAMPLE_RATE as usize;
            let mut samples = Vec::new();
            while samples.len() < limit && decoder.read(&mut samples)? {}
            samples.truncate(limit);
            Ok(samples)
        }));
        match read {
            Ok(Ok(samples)) => Self::new(&samples),
            Ok(Err(DecodeError::Unsupported(text))) => Err(text),
            Ok(Err(DecodeError::Failed(detail))) => {
                log::warn!("VOICE_CLIP_UNREADABLE {detail}");
                Err("This file could not be read as audio. It may be damaged or empty.".into())
            }
            Err(_) => {
                log::warn!("VOICE_CLIP_UNREADABLE the decoder panicked");
                Err("This file could not be read as audio.".into())
            }
        }
    }

    /// The clip of mono `audio` at [`SAMPLE_RATE`].
    pub fn new(audio: &[f32]) -> Result<Self, String> {
        let levels: Vec<f32> = audio
            .chunks(FRAME)
            .map(|frame| (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt())
            .collect();
        let loudest = levels.iter().copied().fold(0.0_f32, f32::max);
        let threshold = (loudest * QUIET).max(FLOOR);
        let heard = |level: &f32| *level > threshold;
        let (Some(first), Some(last)) = (
            levels.iter().position(heard),
            levels.iter().rposition(heard),
        ) else {
            return Err("No speech was heard. Use a recording of one person speaking.".into());
        };
        let seconds = ((last + 1 - first) * FRAME) as f32 / SAMPLE_RATE as f32;
        if seconds < MIN_CLIP_SECS {
            return Err("The recording is too short. Say a full sentence, 5 to 8 seconds.".into());
        }
        let cut = seconds > MAX_CLIP_SECS;
        let end = if cut {
            let longest = first + (MAX_CLIP_SECS * 50.0) as usize;
            (longest - LAST_FRAMES..longest)
                .min_by(|a, b| levels[*a].total_cmp(&levels[*b]))
                .unwrap_or(longest)
                * FRAME
        } else {
            ((last + 1) * FRAME + MARGIN).min(audio.len())
        };
        let start = (first * FRAME).saturating_sub(MARGIN);
        Ok(Self {
            samples: audio[start..end].to_vec(),
            cut,
        })
    }

    pub fn duration_ms(&self) -> u64 {
        self.samples.len() as u64 * 1000 / u64::from(SAMPLE_RATE)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        crate::write_wav(path, SAMPLE_RATE, &self.samples).map_err(|error| error.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `seconds` of a 220 Hz tone at `level`, the way speech would sit in a take.
    fn tone(seconds: f32, level: f32) -> Vec<f32> {
        (0..(seconds * SAMPLE_RATE as f32) as usize)
            .map(|n| level * (n as f32 * 220.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin())
            .collect()
    }

    #[test]
    fn the_quiet_around_the_speech_goes() {
        let audio = [tone(2.0, 0.0), tone(6.0, 0.1), tone(3.0, 0.0)].concat();
        let clip = Clip::new(&audio).unwrap();
        assert!(!clip.cut);
        assert!(
            clip.duration_ms().abs_diff(6_200) < 50,
            "{}",
            clip.duration_ms()
        );
    }

    #[test]
    fn long_speech_ends_in_its_last_pause() {
        let audio = [tone(7.0, 0.5), tone(0.1, 0.0), tone(20.0, 0.5)].concat();
        let clip = Clip::new(&audio).unwrap();
        assert!(clip.cut);
        assert!(
            (7_000..7_100).contains(&clip.duration_ms()),
            "{}",
            clip.duration_ms()
        );
        let steady = Clip::new(&tone(45.0, 0.5)).unwrap();
        assert!(steady.cut && steady.duration_ms() <= 8_000);
    }

    #[test]
    fn short_or_silent_audio_gives_no_clip() {
        let short = [tone(6.0, 0.0), tone(0.5, 0.5)].concat();
        assert!(Clip::new(&short).unwrap_err().contains("too short"));
        assert!(
            Clip::new(&tone(10.0, 0.0))
                .unwrap_err()
                .starts_with("No speech")
        );
        assert!(Clip::new(&[]).is_err());
    }

    #[test]
    fn a_file_keeps_its_high_sounds_and_one_that_is_not_audio_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("take.wav");
        let high: Vec<f32> = (0..48_000 * 2)
            .map(|n| 0.5 * (n as f32 * 10_000.0 * std::f32::consts::TAU / 48_000.0).sin())
            .collect();
        crate::write_wav(&wav, 48_000, &high).unwrap();
        let clip = Clip::read(&wav).unwrap();
        assert!(clip.duration_ms().abs_diff(2_000) < 50);
        let out = dir.path().join("reference.wav");
        clip.write(&out).unwrap();
        assert_eq!(
            hound::WavReader::open(&out).unwrap().spec().sample_rate,
            24_000
        );
        let text = dir.path().join("notes.mp3");
        std::fs::write(&text, b"not audio at all").unwrap();
        assert!(Clip::read(&text).is_err());
        assert!(Clip::read(&dir.path().join("gone.wav")).is_err());
    }
}
