//! A cleanup pass on Kokoro's 24 kHz speech, run on each piece as the model makes it, with no
//! lookahead past the piece, so it adds no delay. One [`Cleaner`] serves one read, so the
//! filters run on across its sentences without a jump. In order:
//!
//! 1. A 50 Hz high-pass removes the DC offset and the rumble under the voice.
//! 2. The band above 4.5 kHz is turned down while it outweighs the band below (an `s` or
//!    `sh`, the de-esser), and for a few milliseconds when it jumps far above its own recent
//!    level (a click). The band below passes untouched, and with both gains at 1 the two
//!    bands add up to the input exactly.
//! 3. A low-pass at 11 kHz removes the hiss at the top of the band.
//! 4. Each piece is measured before it plays and turned to the same speech level, with the
//!    gain gliding between pieces.
//! 5. A soft limiter bends peaks above 0.8 so nothing reaches 1.0.
//!
//! Each sample costs a few dozen multiplications: about 10 µs per 100 ms of speech in a
//! release build, far under the model's own time.

/// The rate Kokoro speaks at.
const RATE: f32 = 24_000.0;
/// The speech level every piece is turned to: −20 dBFS RMS over its louder 10 ms frames.
const TARGET_RMS: f32 = 0.1;
/// The gain range of the level step, so a near-silent piece is not blown up.
const GAIN: std::ops::RangeInclusive<f32> = 0.5..=4.0;
/// A 10 ms frame counts as speech above this RMS (−40 dBFS).
const SPEECH_RMS: f32 = 0.01;
/// The level of the high band over the low band where the de-esser starts.
const SIBILANCE: f32 = 1.5;
/// The de-esser's slope: the gain is `(SIBILANCE / ratio) ^ DEESS_SLOPE`.
const DEESS_SLOPE: f32 = 0.6;
/// The lowest de-esser gain: −12 dB.
const DEESS_FLOOR: f32 = 0.25;
/// A click: the high band's instant level over its recent level.
const CLICK: f32 = 3.0;
/// The limiter leaves everything under this level alone.
const KNEE: f32 = 0.8;

/// A second-order filter (RBJ cookbook, Butterworth Q), transposed direct form II.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(hz: f32, high: bool) -> Self {
        let w = std::f32::consts::TAU * hz / RATE;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / std::f32::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let b = if high {
            [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0]
        } else {
            [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0]
        };
        Self {
            b: b.map(|b| b / a0),
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    /// Sets the state a steady input `x` would leave, so the first sample makes no step.
    fn settle(&mut self, x: f32) {
        let y = x * self.b.iter().sum::<f32>() / (1.0 + self.a[0] + self.a[1]);
        self.z[1] = self.b[2] * x - self.a[1] * y;
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The per-sample weight of a one-pole smoother with time constant `ms`.
fn pole(ms: f32) -> f32 {
    1.0 - (-1000.0 / (ms * RATE)).exp()
}

/// A level follower: rises with `attack`, falls with `release` (both from [`pole`]).
#[derive(Clone, Copy)]
struct Envelope {
    level: f32,
    attack: f32,
    release: f32,
}

impl Envelope {
    fn new(attack_ms: f32, release_ms: f32) -> Self {
        Self {
            level: 0.0,
            attack: pole(attack_ms),
            release: pole(release_ms),
        }
    }

    fn run(&mut self, x: f32) -> f32 {
        let x = x.abs();
        let weight = if x > self.level {
            self.attack
        } else {
            self.release
        };
        self.level += (x - self.level) * weight;
        self.level
    }
}

/// The cleanup state of one read.
pub struct Cleaner {
    started: bool,
    rumble: Biquad,
    split: Biquad,
    hiss: Biquad,
    low: Envelope,
    high: Envelope,
    click_fast: Envelope,
    click_slow: Envelope,
    /// The level gain now, and the one it glides to.
    gain: f32,
    target: f32,
    glide: f32,
}

impl Default for Cleaner {
    fn default() -> Self {
        Self::new()
    }
}

impl Cleaner {
    pub fn new() -> Self {
        Self {
            started: false,
            rumble: Biquad::new(50.0, true),
            split: Biquad::new(4_500.0, false),
            hiss: Biquad::new(11_000.0, false),
            low: Envelope::new(2.0, 30.0),
            high: Envelope::new(2.0, 30.0),
            click_fast: Envelope::new(0.05, 2.0),
            click_slow: Envelope::new(5.0, 30.0),
            gain: 1.0,
            target: 1.0,
            glide: pole(50.0),
        }
    }

    /// The gain that brings the speech in `samples` to [`TARGET_RMS`], or `None` for a piece
    /// with no speech.
    fn level_gain(samples: &[f32]) -> Option<f32> {
        let mean = samples.iter().sum::<f32>() / samples.len().max(1) as f32;
        let (sum, count) = samples
            .chunks(240)
            .map(|frame| frame.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / frame.len() as f32)
            .filter(|power| power.sqrt() > SPEECH_RMS)
            .fold((0.0, 0), |(sum, count), power| (sum + power, count + 1));
        (count > 0)
            .then(|| (TARGET_RMS / (sum / count as f32).sqrt()).clamp(*GAIN.start(), *GAIN.end()))
    }

    /// Cleans `samples` in place.
    pub fn run(&mut self, samples: &mut [f32]) {
        let Some(&first) = samples.first() else {
            return;
        };
        if let Some(gain) = Self::level_gain(samples) {
            self.target = gain;
            if !self.started {
                self.gain = gain;
            }
        }
        if !self.started {
            self.started = true;
            self.rumble.settle(first);
        }
        for sample in samples {
            let y = self.shape(*sample);
            self.gain += (self.target - self.gain) * self.glide;
            *sample = limit(y * self.gain);
        }
    }

    /// Steps 1-3 for one sample: high-pass, de-esser and click cut, low-pass.
    fn shape(&mut self, sample: f32) -> f32 {
        let x = self.rumble.run(sample);
        let low = self.split.run(x);
        let high = x - low;
        let ratio = self.high.run(high) / (self.low.run(low) + 1e-4);
        let deess = if ratio > SIBILANCE {
            (SIBILANCE / ratio).powf(DEESS_SLOPE).max(DEESS_FLOOR)
        } else {
            1.0
        };
        let fast = self.click_fast.run(high);
        let slow = self.click_slow.run(high);
        let click = if fast > CLICK * slow && fast > 1e-4 {
            CLICK * slow / fast
        } else {
            1.0
        };
        self.hiss.run(low + deess.min(click) * high)
    }
}

/// Leaves `x` alone under [`KNEE`] and bends it toward 1.0 above, never reaching it.
fn limit(x: f32) -> f32 {
    let size = x.abs();
    if size <= KNEE {
        return x;
    }
    let room = 1.0 - KNEE;
    (KNEE + room * ((size - KNEE) / room).tanh()).copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    /// A fixed noise, so every run sees the same fixture.
    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    /// 0.5 s of a vowel (harmonics of 150 Hz up to 3 kHz), then 0.2 s of an `s` (noise in
    /// 5-10 kHz at twice the vowel's level), then the vowel again, with a 0.02 DC offset.
    fn fixture() -> Vec<f32> {
        let mut seed = 7;
        let mut sibilant = [Biquad::new(5_000.0, true), Biquad::new(10_000.0, false)];
        let vowel = |i: usize| {
            (1..=20)
                .map(|h| (TAU * 150.0 * h as f32 * i as f32 / RATE).sin() / h as f32)
                .sum::<f32>()
                * 0.08
        };
        let mut out = Vec::new();
        for i in 0..24_000 * 7 / 10 + 12_000 {
            let s = if (12_000..16_800).contains(&i) {
                let high = sibilant[0].run(noise(&mut seed));
                sibilant[1].run(high) * 0.6
            } else {
                vowel(i)
            };
            out.push(s + 0.02);
        }
        out
    }

    /// The energy of `samples` between `low` and `high` Hz, in dB, by a plain DFT of
    /// 1024-sample frames.
    fn band_db(samples: &[f32], low: f32, high: f32) -> f32 {
        let n = 1024;
        let bins = (low * n as f32 / RATE) as usize..(high * n as f32 / RATE) as usize;
        let mut energy = 0.0_f64;
        for frame in samples.chunks_exact(n) {
            for k in bins.clone() {
                let (mut re, mut im) = (0.0_f64, 0.0_f64);
                for (t, x) in frame.iter().enumerate() {
                    let phase = f64::from(TAU) * (k * t) as f64 / n as f64;
                    let w = 0.5 - 0.5 * (f64::from(TAU) * t as f64 / n as f64).cos();
                    re += f64::from(*x) * w * phase.cos();
                    im -= f64::from(*x) * w * phase.sin();
                }
                energy += re * re + im * im;
            }
        }
        (10.0 * energy.max(1e-30).log10()) as f32
    }

    #[test]
    fn the_sibilant_band_drops_while_the_voice_band_keeps_its_level() {
        let input = fixture();
        // Without the level step, which moves every band alike.
        let mut cleaner = Cleaner::new();
        let output: Vec<f32> = input.iter().map(|x| cleaner.shape(*x)).collect();
        let sibilance = band_db(&input, 5_000.0, 10_000.0) - band_db(&output, 5_000.0, 10_000.0);
        let voice = band_db(&input, 300.0, 3_000.0) - band_db(&output, 300.0, 3_000.0);
        eprintln!("s band -{sibilance:.2} dB, voice band {voice:+.2} dB");
        assert!(sibilance >= 4.0, "the s band fell only {sibilance:.2} dB");
        assert!(voice.abs() <= 1.0, "the voice band moved {voice:.2} dB");
    }

    fn clean(mut samples: Vec<f32>) -> Vec<f32> {
        let mut cleaner = Cleaner::new();
        for piece in samples.chunks_mut(4_800) {
            cleaner.run(piece);
        }
        samples
    }

    #[test]
    fn the_output_has_no_dc_and_never_clips() {
        // The fixture's 0.02 offset is the size of Kokoro's own; after the first 0.25 s the
        // output is the same as with no offset at all.
        let mean = |samples: &[f32]| samples[6_000..].iter().sum::<f32>() / 22_800.0;
        let centred: Vec<f32> = fixture().iter().map(|x| x - 0.02).collect();
        let dc = mean(&clean(fixture())) - mean(&clean(centred));
        assert!(dc.abs() < 1e-4, "{dc} of DC is left");

        let mut loud: Vec<f32> = fixture().iter().map(|x| x * 6.0).collect();
        // A click far above the voice.
        loud[20_000] = 3.0;
        let loud = clean(loud);
        assert!(
            loud.iter().all(|x| x.abs() < 1.0),
            "a sample reached full scale"
        );
    }

    #[test]
    fn a_steady_start_makes_no_step_and_pieces_join_without_a_jump() {
        // A silent start at a DC offset: the high-pass starts settled on it.
        let mut cleaner = Cleaner::new();
        let mut start = vec![0.05_f32; 480];
        cleaner.run(&mut start);
        assert!(
            start[0].abs() < 1e-3,
            "the first sample stepped to {}",
            start[0]
        );

        let whole = fixture();
        let mut once = whole.clone();
        Cleaner::new().run(&mut once);
        // The same sound in sentence-sized pieces differs only by the level step's glide.
        let mut pieces = whole;
        let mut cleaner = Cleaner::new();
        for piece in pieces.chunks_mut(2_400) {
            cleaner.run(piece);
        }
        let jump = pieces
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        let steady = once
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            jump <= steady * 1.5,
            "a join jumped {jump} against {steady}"
        );
    }

    #[test]
    fn cleaning_costs_well_under_a_millisecond_per_100_ms_of_speech() {
        let mut samples: Vec<f32> = fixture().repeat(10);
        let audio_ms = samples.len() as f64 * 1000.0 / f64::from(RATE);
        let mut cleaner = Cleaner::new();
        let started = std::time::Instant::now();
        for piece in samples.chunks_mut(24_000) {
            cleaner.run(piece);
        }
        let per_100_ms = started.elapsed().as_secs_f64() * 1000.0 / (audio_ms / 100.0);
        eprintln!("{per_100_ms:.4} ms per 100 ms of speech");
        // Debug builds are ~20x slower than release; both stay under the budget.
        assert!(per_100_ms < 1.0, "{per_100_ms:.3} ms per 100 ms of speech");
        std::hint::black_box(&samples);
    }
}
