//! A voice in 15 numbers, by plain signal math: the pitch, the shape of the sound that the
//! throat and mouth give it (mel cepstrum), and how much that shape moves. It needs no model.
//! It tells a low voice from a high one well, and two alike voices less well than a neural
//! model does.

use super::{Embedder, RATE};
use std::f32::consts::PI;

const FRAME: usize = 400;
const HOP: usize = 320;
const FFT: usize = 512;
const MELS: usize = 26;
const SHAPES: usize = 12;
/// Frames this far under the loudest one carry the room, not the voice.
const QUIET_DB: f32 = 25.0;
/// Fewer frames with a voice than this say nothing about who it is.
const MIN_VOICED: usize = 12;
const PITCH_LOW: f32 = 60.0;
const PITCH_HIGH: f32 = 400.0;

/// What one unit of distance is for each shape number: how much it changes between two pieces
/// of the same voice, so that a sound counts by what it says about the speaker.
const SHAPE_UNIT: [f32; SHAPES] = [3.2, 2.6, 2.4, 2.2, 2.0, 1.9, 1.8, 1.6, 1.5, 1.4, 1.3, 1.2];
/// The same for pitch, in octaves.
const PITCH_UNIT: f32 = 0.12;
/// How much of the distance the shape carries against the pitch.
const SHAPE_SHARE: f32 = 0.35;

pub struct VoicePrint {
    window: Vec<f32>,
    mels: Vec<Vec<(usize, f32)>>,
}

impl Default for VoicePrint {
    fn default() -> Self {
        let window = (0..FRAME)
            .map(|n| 0.54 - 0.46 * (2.0 * PI * n as f32 / (FRAME - 1) as f32).cos())
            .collect();
        Self {
            window,
            mels: mel_bands(),
        }
    }
}

fn mel_bands() -> Vec<Vec<(usize, f32)>> {
    let to_mel = |hz: f32| 2595.0 * (1.0 + hz / 700.0).log10();
    let to_hz = |mel: f32| 700.0 * (10f32.powf(mel / 2595.0) - 1.0);
    let (low, high) = (to_mel(80.0), to_mel(7_600.0));
    let edge = |n: usize| to_hz(low + (high - low) * n as f32 / (MELS + 1) as f32);
    (0..MELS)
        .map(|band| {
            let (left, peak, right) = (edge(band), edge(band + 1), edge(band + 2));
            (0..=FFT / 2)
                .filter_map(|bin| {
                    let hz = bin as f32 * RATE as f32 / FFT as f32;
                    let weight = ((hz - left) / (peak - left)).min((right - hz) / (right - peak));
                    (weight > 0.0).then_some((bin, weight))
                })
                .collect()
        })
        .collect()
}

/// In place, for a length that is a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let step = -2.0 * PI / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (sin, cos) = (step * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
            }
        }
        len <<= 1;
    }
}

impl VoicePrint {
    fn power(&self, frame: &[f32]) -> Vec<f32> {
        let (mut re, mut im) = (vec![0.0; FFT], vec![0.0; FFT]);
        let mut last = frame[0];
        for (n, (sample, window)) in frame.iter().zip(&self.window).enumerate() {
            re[n] = (sample - 0.97 * last) * window;
            last = *sample;
        }
        fft(&mut re, &mut im);
        (0..=FFT / 2)
            .map(|n| re[n] * re[n] + im[n] * im[n])
            .collect()
    }

    /// The mel cepstrum without its first number, which is only the loudness.
    fn shape(&self, frame: &[f32]) -> [f32; SHAPES] {
        let power = self.power(frame);
        let logs: Vec<f32> = self
            .mels
            .iter()
            .map(|band| {
                let sum: f32 = band.iter().map(|(bin, weight)| power[*bin] * weight).sum();
                sum.max(1e-10).ln()
            })
            .collect();
        std::array::from_fn(|k| {
            logs.iter()
                .enumerate()
                .map(|(n, log)| log * (PI * (k + 1) as f32 * (n as f32 + 0.5) / MELS as f32).cos())
                .sum::<f32>()
                * (2.0 / MELS as f32).sqrt()
        })
    }
}

/// The pitch of a frame in Hz, or `None` for a sound without one. `sound` must hold the frame
/// and the longest period after it.
fn pitch(sound: &[f32]) -> Option<f32> {
    let longest = (RATE as f32 / PITCH_LOW) as usize;
    let shortest = (RATE as f32 / PITCH_HIGH) as usize;
    let frame = sound.len().checked_sub(longest + 1)?;
    // Every fourth product is enough to compare the lags, at a quarter of the work.
    let sum = |a: &[f32], b: &[f32]| -> f32 {
        let pairs = a.iter().zip(b).step_by(4);
        pairs.map(|(a, b)| a * b).sum()
    };
    let head = &sound[..frame];
    let energy = sum(head, head);
    let score = |lag: usize| {
        let tail = &sound[lag..lag + frame];
        sum(head, tail) / (energy * sum(tail, tail)).sqrt().max(1e-9)
    };
    let scores: Vec<f32> = (shortest..=longest).map(score).collect();
    let best = scores.iter().copied().fold(0.0, f32::max);
    if best < 0.6 {
        return None;
    }
    // Twice the period fits as well as the period, so the first high peak is the pitch.
    let at = (1..scores.len() - 1).find(|n| {
        scores[*n] >= 0.9 * best && scores[*n] >= scores[n - 1] && scores[*n] >= scores[n + 1]
    })?;
    Some(RATE as f32 / (at + shortest) as f32)
}

impl Embedder for VoicePrint {
    fn embed(&mut self, samples: &[f32]) -> Option<Vec<f32>> {
        const PITCH_FRAME: usize = 800;
        let level = |frame: &[f32]| {
            let power = frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32;
            10.0 * power.max(1e-10).log10()
        };
        let starts = || (0..samples.len().saturating_sub(PITCH_FRAME)).step_by(HOP);
        let loudest = starts()
            .map(|at| level(&samples[at..at + FRAME]))
            .fold(f32::NEG_INFINITY, f32::max);
        let mut shapes: Vec<[f32; SHAPES]> = Vec::new();
        let mut pitches: Vec<f32> = Vec::new();
        for at in starts() {
            let frame = &samples[at..at + FRAME];
            if level(frame) < loudest - QUIET_DB {
                continue;
            }
            // Only sounds with a pitch: an "s" is much the same from everybody.
            if let Some(hz) = pitch(&samples[at..at + PITCH_FRAME]) {
                pitches.push(hz.log2());
                shapes.push(self.shape(frame));
            }
        }
        if shapes.len() < MIN_VOICED {
            return None;
        }
        pitches.sort_by(f32::total_cmp);
        let count = shapes.len() as f32;
        let mut numbers = vec![pitches[pitches.len() / 2] / PITCH_UNIT];
        numbers.extend((0..SHAPES).map(|k| {
            let mean = shapes.iter().map(|shape| shape[k]).sum::<f32>() / count;
            mean / SHAPE_UNIT[k] * SHAPE_SHARE
        }));
        Some(numbers)
    }

    fn same_voice(&self) -> f32 {
        4.0
    }
}
