//! Reads the WAV files the app hands to the engine child.

use crate::asr::{EngineError, PcmSource};
use hound::{SampleFormat, WavReader};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub const SAMPLE_RATE: u32 = 16_000;

/// A closed recording, read a chunk at a time for a retry or a batch-only model.
pub struct Source {
    reader: WavReader<BufReader<File>>,
    read: usize,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = WavReader::open(path).map_err(|error| error.to_string())?;
        let spec = reader.spec();
        if spec.sample_rate != SAMPLE_RATE {
            return Err(format!(
                "sample rate is {} Hz, expected {SAMPLE_RATE} Hz",
                spec.sample_rate
            ));
        }
        match (spec.sample_format, spec.bits_per_sample) {
            (SampleFormat::Float, 32) | (SampleFormat::Int, 8..=32) => Ok(Self { reader, read: 0 }),
            (format, bits) => Err(format!("unsupported sample format {format:?} {bits} bit")),
        }
    }

    pub fn samples(&self) -> u64 {
        u64::from(self.reader.duration())
    }

    fn append<T: hound::Sample>(
        &mut self,
        out: &mut Vec<f32>,
        scale: impl Fn(T) -> f32,
    ) -> Result<bool, hound::Error> {
        let channels = usize::from(self.reader.spec().channels);
        let mut samples = self.reader.samples::<T>();
        let frames = (samples.len() / channels).min(4096);
        for _ in 0..frames {
            let sum = samples
                .by_ref()
                .take(channels)
                .try_fold(0.0, |sum, sample| sample.map(|value| sum + scale(value)))?;
            out.push(sum / channels as f32);
        }
        self.read += frames;
        Ok(samples.len() != 0)
    }
}

impl PcmSource for Source {
    fn duration_ms(&self) -> Option<u64> {
        Some(self.samples() * 1000 / u64::from(SAMPLE_RATE))
    }

    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
        let spec = self.reader.spec();
        match spec.sample_format {
            SampleFormat::Float => self.append(out, |value: f32| value),
            SampleFormat::Int => {
                let scale = 2_f32.powi(i32::from(spec.bits_per_sample) - 1);
                self.append(out, |value: i32| value as f32 / scale)
            }
        }
        .map_err(|error| EngineError::Decode {
            code: hushpen_core::error::ENGINE_BAD_AUDIO,
            text: error.to_string(),
        })
    }

    fn fraction_read(&self) -> f32 {
        self.read as f32 / self.samples().max(1) as f32
    }
}

/// The smoke check and offline benchmarks need the complete sample buffer.
pub fn read_mono_16k(path: &Path) -> Result<Vec<f32>, String> {
    let mut source = Source::open(path)?;
    let mut pcm = Vec::new();
    while source.read(&mut pcm).map_err(|error| error.to_string())? {}
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{WavSpec, WavWriter};

    fn write(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
        let spec = WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        for sample in samples {
            writer.write_sample(*sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn mono_16k_samples_are_scaled_to_unit_range() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write(&path, 16_000, 1, &[0, 16384, -32768]);
        assert_eq!(read_mono_16k(&path).unwrap(), vec![0.0, 0.5, -1.0]);
    }

    #[test]
    fn retry_reads_bounded_chunks_and_includes_the_last_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("retry.wav");
        let mut input = vec![16384; 8192];
        input.push(-32768);
        write(&path, 16_000, 1, &input);
        let mut source = Source::open(&path).unwrap();
        assert_eq!(source.samples(), 8193);
        let mut out = Vec::new();
        assert!(source.read(&mut out).unwrap());
        assert_eq!(out.len(), 4096);
        assert!((0.0..1.0).contains(&source.fraction_read()));
        assert!(source.read(&mut out).unwrap());
        assert!(!source.read(&mut out).unwrap());
        assert_eq!(out.len(), input.len());
        assert_eq!(out.last(), Some(&-1.0));
        assert_eq!(source.fraction_read(), 1.0);
    }

    #[test]
    fn retry_refuses_a_truncated_tail_instead_of_returning_partial_audio() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("short.wav");
        write(&path, 16_000, 1, &[0; 4097]);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_len(file.metadata().unwrap().len() - 1).unwrap();
        let mut source = Source::open(&path).unwrap();
        let mut out = Vec::new();
        assert!(source.read(&mut out).unwrap());
        assert_eq!(
            source.read(&mut out).unwrap_err().code(),
            Some(hushpen_core::error::ENGINE_BAD_AUDIO)
        );
    }

    #[test]
    fn channels_are_averaged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write(&path, 16_000, 2, &[16384, 0, -16384, -16384]);
        assert_eq!(read_mono_16k(&path).unwrap(), vec![0.25, -0.5]);
    }

    #[test]
    fn another_rate_or_a_missing_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write(&path, 44_100, 1, &[1, 2]);
        assert!(read_mono_16k(&path).unwrap_err().contains("44100"));
        assert!(read_mono_16k(&dir.path().join("none.wav")).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_wav_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        std::fs::write(&path, b"this is not audio").unwrap();
        assert!(read_mono_16k(&path).is_err());
    }
}
