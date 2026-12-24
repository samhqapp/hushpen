//! Finds the parts of a recording with speech, by loudness over the noise of the room.

use super::{RATE, Span};

const FRAME: usize = RATE as usize / 50;
const FRAME_MS: u64 = 20;
/// How far speech stands over the noise, in dB.
const OVER_NOISE_DB: f32 = 9.0;
/// Nothing under this counts, however silent the room is.
const FLOOR_DB: f32 = -55.0;
/// The noise can sit no higher than this, or a loud start would hide the first words.
const NOISE_MAX_DB: f32 = -35.0;
/// How fast the noise level follows a room that gets louder, in dB for each frame.
const NOISE_RISE_DB: f32 = 0.02;
/// A pause this long ends a part. Two people rarely change over in less.
const PAUSE_MS: u64 = 300;
/// A shorter part is a click or a cough.
const MIN_MS: u64 = 200;

/// Takes the sound in blocks of any size.
pub struct SpeechFinder {
    rest: Vec<f32>,
    at_ms: u64,
    noise_db: f32,
    open: Option<Span>,
    found: Vec<Span>,
}

impl Default for SpeechFinder {
    fn default() -> Self {
        Self {
            rest: Vec::with_capacity(FRAME),
            at_ms: 0,
            noise_db: NOISE_MAX_DB,
            open: None,
            found: Vec::new(),
        }
    }
}

impl SpeechFinder {
    pub fn push(&mut self, mut samples: &[f32]) {
        while !samples.is_empty() {
            let take = (FRAME - self.rest.len()).min(samples.len());
            self.rest.extend_from_slice(&samples[..take]);
            samples = &samples[take..];
            if self.rest.len() == FRAME {
                self.frame();
                self.rest.clear();
            }
        }
    }

    fn frame(&mut self) {
        let power = self.rest.iter().map(|s| s * s).sum::<f32>() / FRAME as f32;
        // A broken block of not-a-number samples counts as silence.
        let db = 10.0 * power.max(1e-10).log10();
        let db = if db.is_finite() { db } else { -100.0 };
        self.noise_db = if db < self.noise_db {
            db.max(FLOOR_DB - OVER_NOISE_DB)
        } else {
            (self.noise_db + NOISE_RISE_DB).min(NOISE_MAX_DB)
        };
        let (start, end) = (self.at_ms, self.at_ms + FRAME_MS);
        self.at_ms = end;
        if db > (self.noise_db + OVER_NOISE_DB).max(FLOOR_DB) {
            self.open.get_or_insert(Span::new(start, end)).end_ms = end;
        } else if self.open.is_some_and(|open| end - open.end_ms >= PAUSE_MS) {
            self.close();
        }
    }

    fn close(&mut self) {
        if let Some(open) = self.open.take()
            && open.len_ms() >= MIN_MS
        {
            self.found.push(open);
        }
    }

    /// The parts with speech, in order and apart from each other.
    pub fn finish(mut self) -> Vec<Span> {
        self.close();
        self.found
    }
}
