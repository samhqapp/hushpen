//! Who spoke when, on the device and without a network.
//!
//! The steps: [`SpeechFinder`] finds the speech in the sound, [`chunks`] cuts it into pieces of
//! a few seconds, an [`Embedder`] turns each piece into numbers that are close for one voice,
//! and [`group`] puts the pieces of one voice together. [`label`] then gives each line of a
//! transcript its speaker.
//!
//! [`voice_print::VoicePrint`] is the embedder that is always there. A neural one takes its
//! place when its model is installed; the rest of the steps stay the same.

mod grouping;
mod speech;
pub mod voice_print;

pub use grouping::{Grouping, group};
pub use speech::SpeechFinder;

/// The rate of every sample in this module.
pub const RATE: u32 = 16_000;

/// The library that runs a speaker model. `hushpen-tts` opens it, and the package puts it there.
pub const LIBRARY: &str = if cfg!(target_os = "macos") {
    "libtranscribe.dylib"
} else if cfg!(target_os = "windows") {
    "transcribe.dll"
} else {
    "libtranscribe.so"
};

/// A piece of the recording, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Span {
    pub fn new(start_ms: u64, end_ms: u64) -> Self {
        Self { start_ms, end_ms }
    }

    pub fn len_ms(self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }

    fn overlap_ms(self, other: Span) -> u64 {
        self.end_ms
            .min(other.end_ms)
            .saturating_sub(self.start_ms.max(other.start_ms))
    }
}

/// One speaker talking. Speakers count from 0 in the order they first talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    pub span: Span,
    pub speaker: usize,
}

impl Turn {
    /// The line in which `hushpen-tts --speakers` hands this turn to the app.
    pub fn to_line(self) -> String {
        let Span { start_ms, end_ms } = self.span;
        format!("turn {start_ms} {end_ms} {}", self.speaker)
    }

    /// Reads [`Turn::to_line`]. `None` for any other line.
    pub fn from_line(line: &str) -> Option<Self> {
        let mut words = line.strip_prefix("turn ")?.split(' ');
        let mut number = || words.next()?.parse::<u64>().ok();
        let turn = Self {
            span: Span::new(number()?, number()?),
            speaker: usize::try_from(number()?).ok()?,
        };
        words.next().is_none().then_some(turn)
    }
}

/// Turns a voice into numbers.
pub trait Embedder {
    /// The numbers of a piece of 16 kHz sound, or `None` when it holds no usable voice. Every
    /// result has the same length.
    fn embed(&mut self, samples: &[f32]) -> Option<Vec<f32>>;

    /// The mean squared distance under which two groups are one voice.
    fn same_voice(&self) -> f32;
}

/// The longest piece that gets its own voice numbers. Longer pieces are more certain, but they
/// can hold two people.
const CHUNK_MS: u64 = 3_000;
/// A shorter piece than this has too little voice to compare; it takes the nearest speaker.
const MIN_CHUNK_MS: u64 = 700;

/// Cuts speech into pieces of about [`CHUNK_MS`], with no short rest at the end.
pub fn chunks(speech: &[Span]) -> Vec<Span> {
    let mut pieces = Vec::new();
    for span in speech.iter().filter(|span| span.len_ms() > 0) {
        let count = (span.len_ms() + CHUNK_MS / 2).div_ceil(CHUNK_MS).max(1);
        let count = if span.len_ms() <= CHUNK_MS { 1 } else { count };
        for n in 0..count {
            pieces.push(Span::new(
                span.start_ms + span.len_ms() * n / count,
                span.start_ms + span.len_ms() * (n + 1) / count,
            ));
        }
    }
    pieces
}

/// The whole way from speech to turns. `sound` gives the samples of a span, so a long recording
/// never has to be in memory at once.
pub fn diarize(
    speech: &[Span],
    mut sound: impl FnMut(Span) -> Vec<f32>,
    embedder: &mut dyn Embedder,
) -> Vec<Turn> {
    let pieces = chunks(speech);
    let voices = pieces
        .iter()
        .map(|piece| {
            (piece.len_ms() >= MIN_CHUNK_MS)
                .then(|| embedder.embed(&sound(*piece)))
                .flatten()
        })
        .collect::<Vec<_>>();
    group(&pieces, &voices, Grouping::new(embedder.same_voice()))
}

/// The speaker of each line: the one who talks most during it. A line without any turn takes
/// the speaker of the turn nearest to it. `None` only when there are no turns.
pub fn label(lines: &[Span], turns: &[Turn]) -> Vec<Option<usize>> {
    lines
        .iter()
        .map(|line| {
            let mut shares: Vec<(usize, u64)> = Vec::new();
            for turn in turns {
                let ms = line.overlap_ms(turn.span);
                match shares.iter_mut().find(|(who, _)| *who == turn.speaker) {
                    _ if ms == 0 => {}
                    Some((_, share)) => *share += ms,
                    None => shares.push((turn.speaker, ms)),
                }
            }
            shares
                .iter()
                // The first speaker wins a tie.
                .rev()
                .max_by_key(|(_, ms)| *ms)
                .map(|(who, _)| *who)
                .or_else(|| {
                    let away = |turn: &&Turn| {
                        turn.span
                            .start_ms
                            .saturating_sub(line.end_ms)
                            .max(line.start_ms.saturating_sub(turn.span.end_ms))
                    };
                    turns.iter().min_by_key(away).map(|turn| turn.speaker)
                })
        })
        .collect()
}

/// The name a speaker has until the user gives a real one.
pub fn default_name(speaker: usize) -> String {
    format!("Speaker {}", speaker + 1)
}

/// The longest name, in characters.
pub const NAME_CHARS: usize = 60;

/// A name the user typed, on one line, or `None` to go back to the default name.
pub fn clean_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(NAME_CHARS).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests;
