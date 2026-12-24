//! Puts the pieces of one voice together: the two closest groups join again and again until no
//! two are close enough (average linkage).

use super::{Span, Turn};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grouping {
    /// The mean squared distance under which two groups are one voice.
    pub same_voice: f32,
    /// More people than this are not told apart.
    pub max_speakers: usize,
}

impl Grouping {
    pub fn new(same_voice: f32) -> Self {
        Self {
            same_voice,
            max_speakers: 10,
        }
    }
}

/// The time to group grows with the square of the pieces and more, so a long meeting groups
/// this many, spread over its length, and the rest go to the nearest voice.
const MAX_GROUPED: usize = 600;
/// A voice with less speech than this in all is a cough or two people at once.
const MIN_VOICE_MS: u64 = 1_500;
/// Turns of one speaker with a shorter pause between them are one turn.
const JOIN_MS: u64 = 1_000;

fn distance(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

fn usable(voice: &Option<Vec<f32>>) -> Option<&[f32]> {
    voice
        .as_deref()
        .filter(|voice| !voice.is_empty() && voice.iter().all(|n| n.is_finite()))
}

/// Joins the closest groups of `voices` until the limits hold. Returns the members of each.
fn join(voices: &[&[f32]], limits: Grouping) -> Vec<Vec<usize>> {
    let count = voices.len();
    let mut groups: Vec<Vec<usize>> = (0..count).map(|n| vec![n]).collect();
    let mut apart: Vec<f32> = vec![0.0; count * count];
    for a in 0..count {
        for b in 0..a {
            let d = distance(voices[a], voices[b]);
            (apart[a * count + b], apart[b * count + a]) = (d, d);
        }
    }
    let mut live: Vec<usize> = (0..count).collect();
    while live.len() > 1 {
        let mut best = (f32::INFINITY, 0, 0);
        for (n, &a) in live.iter().enumerate() {
            for &b in &live[..n] {
                let d = apart[a * count + b];
                if d < best.0 {
                    best = (d, b, a);
                }
            }
        }
        let (d, into, from) = best;
        if d.is_infinite() || (d > limits.same_voice && live.len() <= limits.max_speakers.max(1)) {
            break;
        }
        let (n_into, n_from) = (groups[into].len() as f32, groups[from].len() as f32);
        for &other in live.iter().filter(|n| **n != into && **n != from) {
            let mean = (n_into * apart[into * count + other]
                + n_from * apart[from * count + other])
                / (n_into + n_from);
            (apart[into * count + other], apart[other * count + into]) = (mean, mean);
        }
        let moved = std::mem::take(&mut groups[from]);
        groups[into].extend(moved);
        live.retain(|n| *n != from);
    }
    groups.retain(|group| !group.is_empty());
    groups
}

fn middle<'a>(voices: impl Iterator<Item = &'a [f32]>) -> Vec<f32> {
    let mut sum: Vec<f32> = Vec::new();
    let mut count = 0.0;
    for voice in voices {
        sum.resize(voice.len(), 0.0);
        sum.iter_mut().zip(voice).for_each(|(sum, n)| *sum += n);
        count += 1.0;
    }
    sum.iter_mut().for_each(|n| *n /= count);
    sum
}

/// Gives each piece a speaker. `voices` holds the numbers of each piece, `None` where a piece
/// has none; such a piece takes the speaker of the piece nearest in time.
pub fn group(pieces: &[Span], voices: &[Option<Vec<f32>>], limits: Grouping) -> Vec<Turn> {
    let known: Vec<(usize, &[f32])> = voices
        .iter()
        .take(pieces.len())
        .enumerate()
        .filter_map(|(n, voice)| Some((n, usable(voice)?)))
        .collect();
    if known.is_empty() {
        // Speech without any voice to compare is one speaker.
        return turns(pieces.iter().map(|piece| (*piece, 0)));
    }
    let step = known.len().div_ceil(MAX_GROUPED);
    let sample: Vec<&(usize, &[f32])> = known.iter().step_by(step).collect();
    let sampled: Vec<&[f32]> = sample.iter().map(|(_, voice)| *voice).collect();
    let mut groups = join(&sampled, limits);
    let speech_ms = |group: &Vec<usize>| -> u64 {
        group
            .iter()
            .map(|n| pieces[sample[*n].0].len_ms())
            .sum::<u64>()
            * step as u64
    };
    let longest = groups.iter().map(speech_ms).max().unwrap_or(0);
    groups.retain(|group| {
        let ms = speech_ms(group);
        ms >= MIN_VOICE_MS || ms == longest
    });
    let middles: Vec<Vec<f32>> = groups
        .iter()
        .map(|group| middle(group.iter().map(|n| sampled[*n])))
        .collect();
    let nearest = |voice: &[f32]| {
        (0..middles.len())
            .min_by(|a, b| distance(voice, &middles[*a]).total_cmp(&distance(voice, &middles[*b])))
            .unwrap_or(0)
    };
    let found: Vec<(usize, usize)> = known
        .iter()
        .map(|(n, voice)| (*n, nearest(voice)))
        .collect();
    let speaker_of = |n: usize| {
        found
            .binary_search_by_key(&n, |(piece, _)| *piece)
            .map_or_else(
                |_| {
                    found
                        .iter()
                        .min_by_key(|(other, _)| gap(pieces[*other], pieces[n]))
                        .map_or(0, |(_, speaker)| *speaker)
                },
                |at| found[at].1,
            )
    };
    turns(
        pieces
            .iter()
            .enumerate()
            .map(|(n, piece)| (*piece, speaker_of(n))),
    )
}

fn gap(a: Span, b: Span) -> u64 {
    a.start_ms
        .saturating_sub(b.end_ms)
        .max(b.start_ms.saturating_sub(a.end_ms))
}

/// Numbers the speakers in the order they talk and joins what one says without a long pause.
fn turns(pieces: impl Iterator<Item = (Span, usize)>) -> Vec<Turn> {
    let mut order: Vec<usize> = Vec::new();
    let mut turns: Vec<Turn> = Vec::new();
    for (span, group) in pieces {
        let speaker = order.iter().position(|g| *g == group).unwrap_or_else(|| {
            order.push(group);
            order.len() - 1
        });
        match turns.last_mut() {
            Some(last)
                if last.speaker == speaker
                    && span.start_ms.saturating_sub(last.span.end_ms) < JOIN_MS =>
            {
                last.span.end_ms = last.span.end_ms.max(span.end_ms);
            }
            _ => turns.push(Turn { span, speaker }),
        }
    }
    turns
}
