//! The Phonon voice models on the Rust runtime `ptts`. They run on the CPU and need no library
//! beside the worker, so every phone and computer can use them.

use crate::backend::{CancelFlag, JobError, LoadError, LoadSpec, Session};
use hushpen_core::error::{SPEECH_FAILED, SPEECH_VOICE_MISSING};
use hushpen_core::phonon::{
    CONFIG_FILE, DEFAULT_VOICE, SAMPLE_RATE, TOKENIZER_FILE, VOICES, WEIGHTS_FILE, find_voice,
};
use ptts::checkpoint::read_config;
use ptts::preprocess::Lang;
use ptts::synth::{DeviceKind, Quant, SpeechOptions, Synth};
use std::sync::Once;

pub fn load(spec: &LoadSpec) -> Result<Box<dyn Session>, LoadError> {
    let failed = |detail: String| LoadError { detail };
    let missing = |name: &str| failed(format!("{} has no {name}", spec.dir.display()));
    let voices: Vec<_> = VOICES.iter().map(|voice| (voice, voice.file())).collect();
    if let Some(name) = [WEIGHTS_FILE, CONFIG_FILE, TOKENIZER_FILE]
        .into_iter()
        .chain(voices.iter().map(|(_, file)| file.as_str()))
        .find(|name| !spec.dir.join(name).is_file())
    {
        return Err(missing(name));
    }
    // The runtime makes its threads once for the whole process.
    static THREADS: Once = Once::new();
    THREADS.call_once(|| xn::set_num_threads(spec.threads));
    let config =
        read_config(spec.dir.join(CONFIG_FILE)).map_err(|error| failed(error.to_string()))?;
    let mut builder = Synth::builder(config, spec.dir.join(WEIGHTS_FILE), Lang::En)
        .tokenizer_file(spec.dir.join(TOKENIZER_FILE))
        .device(DeviceKind::Cpu)
        .quant(Quant::Q80);
    for (voice, file) in &voices {
        builder = builder.add_voice(voice.id, spec.dir.join(file));
    }
    let synth = builder.build().map_err(|error| failed(error.to_string()))?;
    if synth.sample_rate() != SAMPLE_RATE {
        return Err(failed(format!(
            "not a Phonon model: {} Hz",
            synth.sample_rate()
        )));
    }
    Ok(Box::new(PhononSession(synth)))
}

struct PhononSession(Synth);

impl Session for PhononSession {
    fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    fn speak(
        &mut self,
        text: &str,
        voice: Option<&str>,
        speed: f32,
        cancel: &CancelFlag,
        sink: &mut dyn FnMut(&[f32]),
    ) -> Result<(), JobError> {
        let failed = |error: ptts::Error| JobError::Failed {
            code: SPEECH_FAILED,
            detail: error.to_string(),
        };
        let id = voice.unwrap_or(DEFAULT_VOICE);
        let voice = find_voice(id).ok_or_else(|| JobError::Failed {
            code: SPEECH_VOICE_MISSING,
            detail: id.to_owned(),
        })?;
        let mut stretch = Stretch::new(speed);
        let audio = self
            .0
            .stream_with(text, &SpeechOptions::default().voice(voice.id))
            .map_err(failed)?;
        // Dropping the stream stops the model.
        for samples in audio {
            if cancel.is_cancelled() {
                return Err(JobError::Cancelled);
            }
            let samples = samples.map_err(failed)?;
            if speed == 1.0 {
                sink(&samples);
            } else {
                sink(&stretch.push(&samples));
            }
        }
        sink(&stretch.finish());
        Ok(())
    }
}

/// 20 ms: the audio is moved in blocks of this many samples.
const BLOCK: usize = SAMPLE_RATE as usize / 50;
/// How far a block may move from its place to line up with the sound before it: 10 ms.
const SEEK: usize = BLOCK / 2;

/// Plays samples at `speed` times the speed with the same pitch, while they are still being made.
/// The model has a pace of its own (`duration_delta`), but it stops at about 1.3 times and gets
/// words wrong near its ends.
///
/// Each block fades from what would follow the last one into the block that `speed` puts here,
/// moved by up to [`SEEK`] to where the two waves match best (WSOLA). NeuTTS uses it too, at the
/// same rate.
pub(crate) struct Stretch {
    speed: f32,
    samples: Vec<f32>,
    /// Input samples already discarded. Keep the speed calculation on the original timeline.
    discarded: usize,
    /// How many samples came out so far.
    made: usize,
    /// Where the sound that follows the last block starts in `samples`.
    next: usize,
}

impl Stretch {
    pub(crate) fn new(speed: f32) -> Self {
        Self {
            speed,
            samples: Vec::new(),
            discarded: 0,
            made: 0,
            next: 0,
        }
    }

    /// Takes the next samples and returns the audio that no later sample can change.
    pub(crate) fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        self.samples.extend_from_slice(samples);
        let end = self.samples.len();
        let mut out = Vec::new();
        // One block more than a step reads, so at 2x the audio never gets longer than its length.
        while self.place() + SEEK + 2 * BLOCK <= end && self.next + BLOCK <= end {
            self.step(end, &mut out);
        }
        // Neither the crossfade nor any later search can read this prefix again.
        let discard = self.next.min(self.place().saturating_sub(SEEK));
        if discard >= BLOCK {
            self.samples.drain(..discard);
            self.next -= discard;
            self.discarded += discard;
        }
        out
    }

    /// The audio that is left after the last samples.
    pub(crate) fn finish(mut self) -> Vec<f32> {
        let end = self.samples.len();
        let length = ((self.discarded + end) as f32 / self.speed) as usize;
        let left = length.saturating_sub(self.made);
        // Silence after the end, or the last blocks have nothing to fade from and are left out.
        self.samples.resize(end + 2 * BLOCK, 0.0);
        let mut out = Vec::with_capacity(left + BLOCK);
        while out.len() < left && self.step(end, &mut out) {}
        out.truncate(left);
        out
    }

    /// Where `speed` puts the next block.
    fn place(&self) -> usize {
        (self.made as f32 * self.speed) as usize - self.discarded
    }

    /// Adds one block that starts at `end` or before. False when there is no sound for it.
    fn step(&mut self, end: usize, out: &mut Vec<f32>) -> bool {
        let place = self.place();
        let Some(tail) = self.samples.get(self.next..self.next + BLOCK) else {
            return false;
        };
        let best = (place.saturating_sub(SEEK)..=(place + SEEK).min(end))
            .map(|at| {
                let block = &self.samples[at..at + BLOCK];
                let energy: f32 = block.iter().map(|s| s * s).sum();
                let likeness: f32 = block.iter().zip(tail).map(|(a, b)| a * b).sum();
                (at, likeness / (energy + 1e-6).sqrt())
            })
            .max_by(|(_, a), (_, b)| a.total_cmp(b));
        let Some((at, _)) = best else {
            return false;
        };
        let faded = tail.iter().zip(&self.samples[at..]).enumerate();
        out.extend(faded.map(|(index, (old, new))| {
            let part = index as f32 / BLOCK as f32;
            old * (1.0 - part) + new * part
        }));
        self.made += BLOCK;
        self.next = at + BLOCK;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All of `samples` stretched after the last one is there.
    fn stretch(samples: &[f32], speed: f32) -> Vec<f32> {
        let mut stretch = Stretch::new(speed);
        stretch.samples = samples.to_vec();
        stretch.finish()
    }

    #[test]
    fn a_stretched_tone_changes_its_length_and_keeps_its_pitch() {
        let tone: Vec<f32> = (0..SAMPLE_RATE * 2)
            .map(|at| (at as f32 * 200.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin())
            .collect();
        for speed in [0.5, 0.8, 1.25, 2.0] {
            let out = stretch(&tone, speed);
            assert_eq!(out.len(), (tone.len() as f32 / speed) as usize, "{speed}");
            let rises = out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            let pitch = rises as f32 * SAMPLE_RATE as f32 / out.len() as f32;
            assert!((pitch - 200.0).abs() < 4.0, "{speed}: {pitch} Hz");
        }
        assert!(stretch(&[], 2.0).is_empty());
        assert_eq!(stretch(&[0.1; 10], 0.5).len(), 20);
    }

    #[test]
    fn audio_stretched_in_pieces_is_the_audio_stretched_at_once() {
        // A rising tone, so a block in the wrong place shows.
        let sound: Vec<f32> = (0..SAMPLE_RATE)
            .map(|at| (at as f32 * at as f32 * 1e-6).sin())
            .collect();
        for speed in [0.5, 0.95, 1.25, 1.7, 2.0] {
            let whole = stretch(&sound, speed);
            for size in [1, 479, 1920, 7000] {
                let mut stretch = Stretch::new(speed);
                let mut out = Vec::new();
                for piece in sound.chunks(size) {
                    out.extend(stretch.push(piece));
                    assert!(
                        stretch.samples.len() <= 8 * BLOCK,
                        "retained old audio at {speed}x"
                    );
                }
                assert!(
                    out.len() * 10 > whole.len() * 9,
                    "{speed}, {size}: most of it comes before the end"
                );
                out.extend(stretch.finish());
                assert!(out == whole, "{speed}, {size}");
            }
        }
    }

    #[test]
    fn a_folder_without_its_files_names_the_first_one_missing() {
        let dir = tempfile::tempdir().unwrap();
        let spec = LoadSpec {
            dir: dir.path().to_owned(),
            engine: hushpen_core::tts_protocol::TtsEngine::Phonon,
            threads: 1,
            idle: None,
        };
        let error = load(&spec).err().unwrap();
        assert!(error.detail.ends_with("has no model.q8.gguf"), "{error:?}");
        std::fs::write(dir.path().join(WEIGHTS_FILE), b"x").unwrap();
        let error = load(&spec).err().unwrap();
        assert!(error.detail.ends_with("has no config.json"), "{error:?}");
    }
}
