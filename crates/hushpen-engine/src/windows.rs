//! Audio is transcribed in overlapping windows while it is read.
//!
//! whisper computes the log-mel spectrogram of the whole input before its first abort check,
//! so one call over 10 minutes cannot be cancelled in under a second on a slow CPU. Windows
//! of 120 s with 10 s of overlap keep that unabortable step short and give the engine a
//! point to look at the cancel flag between windows. The input is cut while it is read, so an
//! import of any length holds about one window of samples, 8 MB.

use crate::asr::{CancelFlag, EngineError, PcmSource, Segment};

pub const SAMPLE_RATE: usize = 16_000;
pub const WINDOW: usize = 120 * SAMPLE_RATE;
pub const OVERLAP: usize = 10 * SAMPLE_RATE;

/// Silence added after the audio. whisper can drop the last word of a clip that stops on
/// speech, and a recording that ends the moment the user stops talking does exactly that.
pub const TAIL_PAD: usize = SAMPLE_RATE * 3 / 10;

/// One slice of the input, in samples, and the span of it whose segments are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub start: usize,
    pub end: usize,
    /// Segments whose midpoint (in samples from the start of the input) falls in
    /// `keep_from..keep_to` belong to this window.
    pub keep_from: usize,
    pub keep_to: usize,
}

/// Cuts a [`PcmSource`] into windows while it is read, with [`TAIL_PAD`] of silence after its
/// end. Neighbors overlap ([`OVERLAP`] by default) and hand over at the middle of the overlap, so every
/// instant belongs to exactly one window. Only the current window and one read are held.
pub struct Windows<'a> {
    source: &'a mut dyn PcmSource,
    /// The input from `start` on.
    buffer: Vec<f32>,
    start: usize,
    /// Where the next window starts, once the current one is handed out.
    next_start: Option<usize>,
    audio_len: usize,
    ended: bool,
    window: usize,
    overlap: usize,
}

impl<'a> Windows<'a> {
    pub fn new(source: &'a mut dyn PcmSource) -> Self {
        Self::sized(source, WINDOW, OVERLAP)
    }

    /// Windows of `window` samples that overlap by `overlap`.
    pub fn sized(source: &'a mut dyn PcmSource, window: usize, overlap: usize) -> Self {
        Self {
            source,
            buffer: Vec::with_capacity(window + overlap),
            start: 0,
            next_start: Some(0),
            audio_len: 0,
            ended: false,
            window,
            overlap,
        }
    }

    /// The next window and its samples, or `None` after the last one. `cancel` is checked
    /// between reads. A source with no samples at all is [`EngineError::NoAudio`].
    pub fn next(&mut self, cancel: &CancelFlag) -> Result<Option<(Window, &[f32])>, EngineError> {
        self.next_with(cancel, &mut |_| {})
    }

    /// Offer each growing prefix for speculative work. Only a finished
    /// window supplies the definitive audio and boundaries.
    pub fn next_with(
        &mut self,
        cancel: &CancelFlag,
        prepare: &mut dyn FnMut(&[f32]),
    ) -> Result<Option<(Window, &[f32])>, EngineError> {
        let Some(start) = self.next_start.take() else {
            return Ok(None);
        };
        self.buffer.drain(..start - self.start);
        self.start = start;
        // One sample past the window tells a full window from the last one.
        while !self.ended && self.buffer.len() <= self.window {
            if cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            let before = self.buffer.len();
            self.ended = !self.source.read(&mut self.buffer)?;
            self.audio_len += self.buffer.len() - before;
            if !self.ended && self.buffer.len() < self.window {
                prepare(&self.buffer);
            }
            if self.ended {
                if self.audio_len == 0 {
                    return Err(EngineError::NoAudio);
                }
                self.buffer.resize(self.buffer.len() + TAIL_PAD, 0.0);
            }
        }
        let len = self.buffer.len().min(self.window);
        let end = start + len;
        let last = self.ended && self.buffer.len() <= self.window;
        if !last {
            self.next_start = Some(end - self.overlap);
        }
        let window = Window {
            start,
            end,
            keep_from: if start == 0 {
                0
            } else {
                start + self.overlap / 2
            },
            keep_to: if last {
                usize::MAX
            } else {
                end - self.overlap / 2
            },
        };
        Ok(Some((window, &self.buffer[..len])))
    }

    /// Samples of audio read so far, without the pad.
    pub fn audio_len(&self) -> usize {
        self.audio_len
    }

    pub fn fraction_read(&self) -> f32 {
        self.source.fraction_read()
    }
}

fn ms(samples: usize) -> u64 {
    (samples * 1000 / SAMPLE_RATE) as u64
}

/// How far a word's time may be off between the two windows that both heard it. Whisper
/// times a whole segment, so a word inside a long one is placed by its share of the text.
const SEAM_SLACK_MS: u64 = 5_000;

/// Joins the segments of neighboring windows. Both windows hear the overlap and each cuts it
/// into segments its own way, so keeping whole segments by time wrote a phrase twice when its
/// two versions fell on both sides of the hand-over ("we your majesty ness" twice). The seam
/// goes in the middle of the longest run of words both windows wrote for the overlap instead:
/// a phrase heard twice is written once, and one said twice lines up with itself and stays twice.
#[derive(Debug, Default)]
pub struct Join {
    segments: Vec<Segment>,
    /// The end of the last window, in input time.
    end_ms: u64,
}

/// One word of a segment: its byte offset (with the space before it) and its time.
#[derive(Debug, Clone, Copy)]
struct Word {
    segment: usize,
    at: usize,
    start_ms: u64,
    mid_ms: u64,
}

impl Join {
    /// Adds a window's segments, in time from the start of the window.
    pub fn add(&mut self, window: &Window, found: Vec<Segment>) {
        let offset = ms(window.start);
        let mut found: Vec<Segment> = found
            .into_iter()
            .map(|s| Segment {
                start_ms: s.start_ms + offset,
                end_ms: s.end_ms + offset,
                text: s.text,
            })
            .collect();
        if !self.segments.is_empty() && !found.is_empty() {
            self.seam(window, &mut found);
        }
        self.segments.append(&mut found);
        self.end_ms = ms(window.end);
    }

    pub fn into_segments(self) -> Vec<Segment> {
        self.segments
    }

    fn seam(&mut self, window: &Window, found: &mut Vec<Segment>) {
        let (from, to) = (ms(window.start), self.end_ms);
        let first = self
            .segments
            .iter()
            .position(|s| s.end_ms + SEAM_SLACK_MS > from)
            .unwrap_or(self.segments.len());
        let old = words(&self.segments[first..]);
        let new = words(found);
        let old_keys: Vec<String> = old
            .iter()
            .map(|w| key(&self.segments[first..], w))
            .collect();
        let new_keys: Vec<String> = new.iter().map(|w| key(found, w)).collect();
        let near = |i: usize, j: usize| {
            !old_keys[i].is_empty()
                && old_keys[i] == new_keys[j]
                && old[i].mid_ms + SEAM_SLACK_MS > from
                && new[j].mid_ms < to + SEAM_SLACK_MS
                && old[i].mid_ms.abs_diff(new[j].mid_ms) <= SEAM_SLACK_MS
        };
        // Longest common run of words; on a tie the one whose two copies are closest in time.
        let mut run = vec![0_usize; new.len() + 1];
        let mut best: Option<(usize, u64, usize, usize)> = None;
        for (i, word) in old.iter().enumerate() {
            for j in (0..new.len()).rev() {
                run[j + 1] = if near(i, j) { run[j] + 1 } else { 0 };
                let len = run[j + 1];
                let gap = word.mid_ms.abs_diff(new[j].mid_ms);
                if len >= 2 && best.is_none_or(|(l, g, ..)| len > l || (len == l && gap < g)) {
                    best = Some((len, gap, i + 1 - len, j + 1 - len));
                }
            }
        }
        let (old_cut, new_cut) = match best {
            Some((len, _, i, j)) => (i + len / 2, j + len / 2),
            // No shared run: hand over at the middle of the overlap, word by word.
            None => {
                let middle = ms(window.keep_from);
                (
                    old.iter()
                        .position(|w| w.mid_ms >= middle)
                        .unwrap_or(old.len()),
                    new.iter()
                        .position(|w| w.mid_ms >= middle)
                        .unwrap_or(new.len()),
                )
            }
        };
        if let Some(cut) = old.get(old_cut) {
            let index = first + cut.segment;
            self.segments.truncate(index + 1);
            let last = &mut self.segments[index];
            last.text.truncate(cut.at);
            last.end_ms = cut.start_ms.max(last.start_ms);
            if last.text.trim().is_empty() {
                self.segments.pop();
            }
        }
        match new.get(new_cut) {
            Some(cut) => {
                found.drain(..cut.segment);
                let head = &mut found[0];
                head.text.drain(..cut.at);
                head.start_ms = cut.start_ms.min(head.end_ms);
            }
            None => found.clear(),
        }
    }
}

/// The words of `segments`, each timed by its share of its segment's text.
fn words(segments: &[Segment]) -> Vec<Word> {
    let mut all = Vec::new();
    for (segment, s) in segments.iter().enumerate() {
        let len = s.text.len().max(1) as u64;
        let time = |at: usize| s.start_ms + (s.end_ms.saturating_sub(s.start_ms)) * at as u64 / len;
        let mut starts = vec![0];
        let mut prev_space = false;
        for (at, c) in s.text.char_indices() {
            if c.is_whitespace() && !prev_space && at > 0 {
                starts.push(at);
            }
            prev_space = c.is_whitespace();
        }
        starts.push(s.text.len());
        for pair in starts.windows(2) {
            all.push(Word {
                segment,
                at: pair[0],
                start_ms: time(pair[0]),
                mid_ms: time((pair[0] + pair[1]) / 2),
            });
        }
    }
    all
}

/// A word without case or punctuation, so "Majesty," and "majesty" match.
fn key(segments: &[Segment], word: &Word) -> String {
    let text = &segments[word.segment].text[word.at..];
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    text[..end]
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Takes the pad out of the result again: a segment that starts inside it is dropped (whisper
/// can invent words for silence) and one that runs into it ends where the audio ends.
pub fn clip_to_audio(segments: Vec<Segment>, audio_samples: usize) -> Vec<Segment> {
    let audio_ms = (audio_samples * 1000 / SAMPLE_RATE) as u64;
    segments
        .into_iter()
        .filter(|s| s.start_ms < audio_ms)
        .map(|s| Segment {
            end_ms: s.end_ms.min(audio_ms),
            ..s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asr::SliceSource;

    fn seg(start_ms: u64, end_ms: u64, text: &str) -> Segment {
        Segment {
            start_ms,
            end_ms,
            text: text.into(),
        }
    }

    /// The sample at input index `index`. Never zero, so the pad shows, and exact in `f32`.
    fn value(index: usize) -> f32 {
        (index % 10_007 + 1) as f32
    }

    /// `len` samples of [`value`], given in reads whose sizes cycle through `reads`.
    struct Ramp {
        len: usize,
        given: usize,
        reads: Vec<usize>,
        calls: usize,
    }

    impl Ramp {
        fn new(len: usize, reads: &[usize]) -> Self {
            Self {
                len,
                given: 0,
                reads: reads.to_vec(),
                calls: 0,
            }
        }
    }

    impl PcmSource for Ramp {
        fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
            let size = self.reads[self.calls % self.reads.len()];
            self.calls += 1;
            let end = (self.given + size).min(self.len);
            out.extend((self.given..end).map(value));
            self.given = end;
            Ok(self.given < self.len)
        }

        fn fraction_read(&self) -> f32 {
            self.given as f32 / self.len as f32
        }
    }

    /// Every window of `source`, after checking that each one holds exactly the input at its
    /// span followed by silence.
    fn cut(source: &mut dyn PcmSource, audio_len: usize) -> Vec<Window> {
        let mut windows = Windows::new(source);
        let mut all = Vec::new();
        let cancel = CancelFlag::new();
        while let Some((window, samples)) = windows.next(&cancel).unwrap() {
            assert_eq!(samples.len(), window.end - window.start);
            for (offset, sample) in samples.iter().enumerate() {
                let index = window.start + offset;
                let expected = if index < audio_len { value(index) } else { 0.0 };
                assert_eq!(*sample, expected, "sample {index}");
            }
            all.push(window);
        }
        all
    }

    fn ramp(len: usize, reads: &[usize]) -> Vec<Window> {
        cut(&mut Ramp::new(len, reads), len)
    }

    #[test]
    fn input_that_fills_one_window_with_its_pad_is_one_window() {
        let windows = ramp(WINDOW - TAIL_PAD, &[4_096]);
        assert_eq!(
            windows,
            [Window {
                start: 0,
                end: WINDOW,
                keep_from: 0,
                keep_to: usize::MAX,
            }]
        );
    }

    #[test]
    fn long_input_overlaps_by_ten_seconds() {
        let len = 600 * SAMPLE_RATE;
        let windows = ramp(len, &[1_152]);
        assert_eq!(windows.len(), 6);
        for pair in windows.windows(2) {
            assert_eq!(pair[0].end - pair[1].start, OVERLAP);
        }
        assert_eq!(windows.last().map(|w| w.end), Some(len + TAIL_PAD));
    }

    #[test]
    fn every_instant_has_one_owner() {
        let windows = ramp(300 * SAMPLE_RATE + 123, &[1, 7, 1_152, 4_096]);
        assert_eq!(windows[0].keep_from, 0);
        for pair in windows.windows(2) {
            assert_eq!(pair[0].keep_to, pair[1].keep_from);
        }
        assert_eq!(windows.last().map(|w| w.keep_to), Some(usize::MAX));
    }

    #[test]
    fn the_last_window_can_be_short() {
        let len = WINDOW + 20 * SAMPLE_RATE;
        let windows = ramp(len, &[4_096]);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[1].start, WINDOW - OVERLAP);
        assert_eq!(windows[1].end, len + TAIL_PAD);
    }

    #[test]
    fn the_cut_does_not_depend_on_the_read_sizes() {
        let len = 250 * SAMPLE_RATE + 9;
        let reference = ramp(len, &[len]);
        for reads in [&[1_usize, 4_095][..], &[OVERLAP - 1], &[WINDOW + 1]] {
            assert_eq!(ramp(len, reads), reference, "{reads:?}");
        }
        let pcm: Vec<f32> = (0..len).map(value).collect();
        assert_eq!(cut(&mut SliceSource::new(&pcm), len), reference);
    }

    #[test]
    fn an_hour_is_cut_without_holding_more_than_a_window() {
        let mut source = Ramp::new(3_600 * SAMPLE_RATE, &[1_152]);
        let mut windows = Windows::new(&mut source);
        let cancel = CancelFlag::new();
        let mut count = 0;
        while windows.next(&cancel).unwrap().is_some() {
            count += 1;
            assert!(windows.buffer.capacity() <= WINDOW + OVERLAP);
        }
        assert_eq!(count, 33);
    }

    #[test]
    fn a_cancel_stops_the_reads_mid_stream() {
        let mut source = Ramp::new(600 * SAMPLE_RATE, &[1_152]);
        let cancel = CancelFlag::new();
        let mut windows = Windows::new(&mut source);
        assert!(windows.next(&cancel).unwrap().is_some());
        cancel.cancel();
        assert_eq!(windows.next(&cancel), Err(EngineError::Cancelled));
        drop(windows);
        assert!(source.given < 2 * WINDOW, "read {} samples", source.given);
    }

    #[test]
    fn a_source_with_no_samples_is_no_audio() {
        let mut source = SliceSource::new(&[]);
        let mut windows = Windows::new(&mut source);
        assert_eq!(windows.next(&CancelFlag::new()), Err(EngineError::NoAudio));
    }

    #[test]
    fn the_pad_never_shows_in_the_segments() {
        let audio = 2 * SAMPLE_RATE;
        let kept = clip_to_audio(
            vec![
                seg(0, 1_000, "inside"),
                seg(1_500, 2_200, "runs into the pad"),
                seg(2_000, 2_300, "only in the pad"),
            ],
            audio,
        );
        let spans: Vec<_> = kept.iter().map(|s| (s.start_ms, s.end_ms)).collect();
        assert_eq!(spans, [(0, 1_000), (1_500, 2_000)]);
    }

    /// The text of the first two windows of a 300 s input, joined. The second starts at 110 s.
    fn join(first: Vec<Segment>, second: Vec<Segment>) -> (String, Vec<Segment>) {
        let windows = ramp(300 * SAMPLE_RATE, &[4_096]);
        let mut join = Join::default();
        join.add(&windows[0], first);
        join.add(&windows[1], second);
        let segments = join.into_segments();
        let text = segments.iter().map(|s| s.text.as_str()).collect();
        (text, segments)
    }

    #[test]
    fn segments_move_to_input_time_and_the_overlap_is_split_once() {
        let (text, segments) = join(
            vec![
                seg(100_000, 108_000, " early"),
                seg(111_000, 113_000, " in the overlap, first half"),
            ],
            vec![
                seg(1_000, 3_000, " in the overlap, first half"),
                seg(6_000, 8_000, " in the overlap, second half"),
                seg(30_000, 32_000, " later"),
            ],
        );
        assert_eq!(
            text,
            " early in the overlap, first half in the overlap, second half later"
        );
        assert_eq!(segments.last().map(|s| s.end_ms), Some(142_000));
    }

    #[test]
    fn a_phrase_both_windows_heard_is_written_once() {
        // The first window's segment ends before the hand-over at 115 s, the second window's
        // version of the same words ends after it, so both used to be kept.
        let (text, _) = join(
            vec![seg(110_000, 114_500, " and so we your majesty ness")],
            vec![seg(2_000, 8_000, " we your majestiness said the king")],
        );
        assert_eq!(text, " and so we your majestiness said the king");
    }

    #[test]
    fn a_phrase_said_twice_is_kept_twice() {
        let (text, _) = join(
            vec![
                seg(103_000, 107_000, " hello there"),
                seg(111_000, 113_000, " hello there"),
                seg(117_500, 119_000, " friend"),
            ],
            vec![
                seg(1_000, 3_000, " hello there"),
                seg(7_500, 9_000, " friend"),
                seg(20_000, 22_000, " later"),
            ],
        );
        assert_eq!(text, " hello there hello there friend later");
    }

    #[test]
    fn with_no_shared_words_the_overlap_is_split_at_its_middle() {
        let (text, _) = join(
            vec![
                seg(111_000, 113_000, " alpha"),
                seg(117_000, 119_000, " beta"),
            ],
            vec![seg(1_000, 3_000, " gamma"), seg(7_000, 9_000, " delta")],
        );
        assert_eq!(text, " alpha delta");
    }
}
