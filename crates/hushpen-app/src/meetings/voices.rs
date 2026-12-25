//! Reads the voices out of a recorded track. A long meeting is never in memory at once.

use hound::WavReader;
use hushpen_core::speakers::{RATE, Span, SpeechFinder, Turn, diarize, voice_print::VoicePrint};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Samples read at once: one second.
const BLOCK: usize = RATE as usize;

type Track = WavReader<BufReader<File>>;

fn open(path: &Path) -> Result<Track, hound::Error> {
    let track = WavReader::open(path)?;
    let spec = track.spec();
    if spec.sample_rate != RATE || spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(hound::Error::Unsupported);
    }
    Ok(track)
}

fn samples(track: &mut Track, count: usize) -> Vec<f32> {
    track
        .samples::<i16>()
        .take(count)
        .map_while(Result::ok)
        .map(|sample| f32::from(sample) / 32_768.0)
        .collect()
}

fn piece(track: &mut Track, span: Span) -> Vec<f32> {
    let at = |ms: u64| ms * u64::from(RATE) / 1_000;
    let start = u32::try_from(at(span.start_ms)).unwrap_or(u32::MAX);
    if start >= track.duration() || track.seek(start).is_err() {
        return Vec::new();
    }
    samples(track, at(span.len_ms()) as usize)
}

/// The parts of a track with speech.
pub fn speech(path: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<Span>, hound::Error> {
    let mut track = open(path)?;
    let mut finder = SpeechFinder::default();
    loop {
        let block = samples(&mut track, BLOCK);
        if block.is_empty() || stop() {
            break;
        }
        finder.push(&block);
    }
    Ok(finder.finish())
}

/// The longest stretch that is written down at once. A dictation waits for one stretch at most,
/// not for the whole meeting.
const STRETCH_MS: u64 = 60_000;
/// A longer silence is skipped, which is faster and gives a model nothing to make up.
const SILENCE_MS: u64 = 5_000;
/// Sound kept around a stretch, so no word loses its first or last sound.
const EDGE_MS: u64 = 250;

/// Cuts a track at its pauses. Talk without any pause is cut at the full length.
pub fn stretches(speech: &[Span]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for span in speech {
        let mut rest = *span;
        while rest.len_ms() > STRETCH_MS {
            let cut = rest.start_ms + STRETCH_MS;
            out.push(Span::new(rest.start_ms, cut));
            rest.start_ms = cut;
        }
        match out.last_mut() {
            Some(last)
                if rest.start_ms - last.end_ms <= SILENCE_MS
                    && rest.end_ms - last.start_ms <= STRETCH_MS =>
            {
                last.end_ms = rest.end_ms;
            }
            _ => out.push(rest),
        }
    }
    for at in 0..out.len() {
        let before = at.checked_sub(1).map_or(0, |before| out[before].end_ms);
        out[at].start_ms = out[at].start_ms.saturating_sub(EDGE_MS).max(before);
        let after = out.get(at + 1).map_or(u64::MAX, |after| after.start_ms);
        out[at].end_ms = (out[at].end_ms + EDGE_MS).min(after);
    }
    out
}

/// Copies one stretch of a track into its own file.
pub fn copy(from: &Path, span: Span, to: &Path) -> Result<(), hound::Error> {
    let mut track = open(from)?;
    let mut out = hound::WavWriter::create(to, track.spec())?;
    let at = |ms: u64| u32::try_from(ms * u64::from(RATE) / 1_000).unwrap_or(u32::MAX);
    track.seek(at(span.start_ms).min(track.duration()))?;
    for sample in track.samples::<i16>().take(at(span.len_ms()) as usize) {
        out.write_sample(sample?)?;
    }
    out.finalize()
}

/// Who speaks when. `stop` is asked between the pieces; a stopped search finds nobody.
pub fn turns(
    path: &Path,
    speech: &[Span],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Turn>, hound::Error> {
    let mut track = open(path)?;
    let sound = |span| {
        if stop() {
            Vec::new()
        } else {
            piece(&mut track, span)
        }
    };
    let turns = diarize(speech, sound, &mut VoicePrint::default());
    Ok(if stop() { Vec::new() } else { turns })
}

/// Tells which of two tracks is louder in a span.
pub struct Loudness {
    you: Track,
    them: Track,
}

impl Loudness {
    pub fn open(you: &Path, them: &Path) -> Result<Self, hound::Error> {
        Ok(Self {
            you: open(you)?,
            them: open(them)?,
        })
    }

    pub fn them(&mut self, span: Span) -> bool {
        power(&piece(&mut self.them, span)) > power(&piece(&mut self.you, span))
    }
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_cut_at_its_pauses_and_long_silence_is_skipped() {
        let speech = [
            Span::new(1_000, 20_000),
            Span::new(21_000, 50_000),
            // Too long to join the first two.
            Span::new(51_000, 70_000),
            // After a long silence.
            Span::new(90_000, 95_000),
        ];
        assert_eq!(
            stretches(&speech),
            [
                Span::new(750, 50_250),
                Span::new(50_750, 70_250),
                Span::new(89_750, 95_250)
            ]
        );
        assert_eq!(stretches(&[]), []);
    }

    #[test]
    fn talk_without_a_pause_is_cut_without_a_gap_or_an_overlap() {
        let cut = stretches(&[Span::new(0, 150_000)]);
        assert_eq!(
            cut,
            [
                Span::new(0, 60_000),
                Span::new(60_000, 120_000),
                Span::new(120_000, 150_250)
            ]
        );
    }

    #[test]
    fn a_stretch_is_copied_sample_for_sample() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        let samples: Vec<f32> = (0..32_000).map(|n| (n % 100) as f32 / 200.0).collect();
        hushpen_audio::write_wav(&from, RATE, &samples).unwrap();
        copy(&from, Span::new(500, 1_500), &to).unwrap();
        let whole = piece(&mut open(&from).unwrap(), Span::new(500, 1_500));
        assert_eq!(whole.len(), 16_000);
        assert_eq!(piece(&mut open(&to).unwrap(), Span::new(0, 5_000)), whole);
        // Past the end there is nothing, and that is no error.
        copy(&from, Span::new(9_000, 9_500), &to).unwrap();
        assert_eq!(open(&to).unwrap().duration(), 0);
    }
}
