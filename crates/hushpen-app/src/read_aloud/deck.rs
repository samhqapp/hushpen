//! One sound of Read aloud: the speech made so far, the work that makes the rest, and which words
//! sound at which moment. The text of the page has a deck, and the sample of a voice has another,
//! so a sample never costs the read its place.

use super::Request;
use hushpen_audio::Player;
use hushpen_speech::{chunk_ranges, sentence_ranges};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The time a byte of text takes at normal speed, for a part that is not made yet.
const MS_PER_BYTE: f64 = 65.0;

/// A synthesis on its way.
pub(super) struct Job {
    pub id: u64,
    pub stop: Arc<AtomicBool>,
    pub done: usize,
    pub total: usize,
    /// The parts kept from an earlier voice, before the first one this job makes.
    pub kept: usize,
    /// Play the audio as it arrives.
    pub play: bool,
    /// Go to this byte of the text as soon as its sound is made.
    pub jump: Option<usize>,
    /// Write the audio here once it is complete.
    pub export_to: Option<PathBuf>,
}

/// The speech made for one request so far. The player holds the samples.
pub(super) struct Audio {
    pub request: Request,
    pub player: Player,
    pub pieces: Pieces,
    pub complete: bool,
    /// The name of the voice and the language it speaks, such as `en`, for the History row.
    pub voice_name: String,
    pub language: Option<String>,
    /// The first part has another voice or speed than the rest.
    pub mixed: bool,
    /// An earlier read of the same text is in History already.
    pub in_history: bool,
    /// The History row of this read, where its place is kept.
    pub row: Option<String>,
    /// The place that is kept there.
    pub kept_at: Option<u64>,
    /// The name of the file the text came from.
    pub name: Option<String>,
}

/// How far a read is, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timeline {
    pub position: u64,
    /// The sound that is made.
    pub made: u64,
    /// The length of the whole read: an estimate until all of it is made.
    pub total: u64,
}

#[derive(Default)]
pub(super) struct Deck {
    pub job: Option<Job>,
    pub audio: Option<Audio>,
}

impl Deck {
    /// Sound plays, or is being made to play.
    pub fn playing(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.play)
            || self
                .audio
                .as_ref()
                .is_some_and(|audio| audio.player.is_playing())
    }

    /// The user waits for the voice: for its first sound, or for the place they went to.
    pub fn starting(&self) -> bool {
        let silent = |audio: &Audio| audio.player.duration_ms() == 0;
        self.job
            .as_ref()
            .is_some_and(|job| job.play && (job.jump.is_some() || self.audio.iter().any(silent)))
    }

    /// Ends the work, if any. The sound made so far stays.
    pub fn halt(&mut self) {
        if let Some(job) = self.job.take() {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn clear(&mut self) {
        self.halt();
        self.audio = None;
    }

    /// Stops the sound where it is. The rest is still made.
    pub fn pause(&mut self) {
        if let Some(job) = &mut self.job {
            job.play = false;
        }
        if let Some(audio) = &mut self.audio {
            audio.player.pause();
        }
    }

    /// Goes on from where the sound stopped, and from the start after the end.
    pub fn resume(&mut self) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        if let Some(job) = &mut self.job {
            job.play = true;
            // At the end of what is made, `play` would start again from the beginning. The next
            // piece of sound goes on instead.
            if job.jump.is_some() || audio.player.position_ms() >= audio.player.duration_ms() {
                return;
            }
        }
        audio.player.play();
    }

    /// Goes to `ms`, as far as the sound is made.
    pub fn seek(&mut self, ms: u64) {
        if let Some(job) = &mut self.job {
            job.jump = None;
        }
        let Some(audio) = &mut self.audio else {
            return;
        };
        audio.player.seek_ms(ms);
        if self.job.as_ref().is_some_and(|job| job.play) && !audio.player.is_playing() {
            self.resume();
        }
    }

    /// Goes to the word at `byte` and plays from there, at once or as soon as its sound is made.
    pub fn play_from(&mut self, byte: usize) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        match (audio.pieces.time_of(byte), &mut self.job) {
            (None, Some(job)) => {
                job.jump = Some(byte);
                job.play = true;
                audio.player.pause();
            }
            (ms, _) => {
                self.seek(ms.unwrap_or(0));
                if self.at_the_end() {
                    // Nothing sounds from there, and playing would start over.
                    self.pause();
                } else {
                    self.resume();
                }
            }
        }
    }

    /// All the sound is made and the place is behind it, such as at a last sentence of only signs.
    fn at_the_end(&self) -> bool {
        self.job.is_none()
            && self
                .audio
                .as_ref()
                .is_some_and(|audio| audio.player.position_ms() >= audio.player.duration_ms())
    }

    /// Takes the next piece of sound, which belongs to part `done` of the job.
    pub fn append(&mut self, samples: &[f32], done: usize, total: usize) {
        let (Some(job), Some(audio)) = (&mut self.job, &mut self.audio) else {
            return;
        };
        audio.player.append(samples);
        (job.done, job.total) = (job.kept + done, job.kept + total);
        audio.pieces.made(job.done, audio.player.duration_ms());
        if let Some(ms) = job.jump.and_then(|byte| audio.pieces.time_of(byte)) {
            job.jump = None;
            audio.player.seek_ms(ms);
        }
        if job.play && job.jump.is_none() && !audio.player.is_playing() {
            audio.player.play();
        }
    }

    /// The job ended and all of its sound is here, so the last part is whole too.
    pub fn finish(&mut self) -> Option<Job> {
        let job = self.job.take();
        if let Some(audio) = &mut self.audio {
            audio.complete = true;
            audio.pieces.finish();
            let jump = job.as_ref().and_then(|job| job.jump);
            if let Some(ms) = jump.and_then(|byte| audio.pieces.time_of(byte)) {
                audio.player.seek_ms(ms);
                if job.as_ref().is_some_and(|job| job.play) && ms < audio.player.duration_ms() {
                    audio.player.play();
                }
            }
        }
        job
    }

    pub fn timeline(&self) -> Timeline {
        self.audio.as_ref().map_or_else(Timeline::default, |audio| {
            let made = audio.player.duration_ms();
            let total = if audio.complete {
                made
            } else {
                audio.pieces.total_ms(audio.request.speed).max(made)
            };
            Timeline {
                position: audio.player.position_ms(),
                made,
                total,
            }
        })
    }

    /// The sentence that sounds now, by its place in [`Pieces::sentences`].
    pub fn sentence(&self) -> Option<usize> {
        let audio = self.audio.as_ref()?;
        let waiting = self.job.as_ref().and_then(|job| job.jump);
        let byte = waiting.unwrap_or_else(|| {
            let ms = audio.player.position_ms();
            audio.pieces.byte_at(ms, audio.request.speed)
        });
        audio.pieces.sentence_of(byte)
    }
}

/// Which words sound when: the parts of the text the voice speaks one by one, in bytes, and the
/// moment the sound of each ends.
pub(super) struct Pieces {
    parts: Vec<Range<usize>>,
    /// The end of each part that has sound. The last one grows while that part is spoken.
    ends: Vec<u64>,
    /// Every part has all of its sound, the last one too.
    whole: bool,
    /// Every sentence of the text, in bytes.
    pub sentences: Vec<Range<usize>>,
}

impl Pieces {
    pub fn of(text: &str) -> Self {
        Self {
            parts: chunk_ranges(text),
            ends: Vec::new(),
            whole: false,
            sentences: sentence_ranges(text),
        }
    }

    /// The same text from `byte` on spoken anew: what came before keeps its sound, which ends at
    /// `ms`.
    pub fn cut(&self, text: &str, byte: usize, ms: u64) -> Self {
        let whole = self.parts.iter().take_while(|part| part.end <= byte);
        let mut parts: Vec<_> = whole.cloned().collect();
        let mut ends: Vec<u64> = self.ends.iter().copied().take(parts.len()).collect();
        if let Some(part) = self.parts.get(parts.len()).filter(|part| part.start < byte) {
            parts.push(part.start..byte);
            ends.push(ms);
        }
        let rest = chunk_ranges(&text[byte..]);
        parts.extend(rest.into_iter().map(|r| r.start + byte..r.end + byte));
        Self {
            parts,
            ends,
            whole: false,
            sentences: self.sentences.clone(),
        }
    }

    /// The parts of a read that is whole, as History keeps them: see [`Pieces::of_kept`].
    pub fn kept(&self) -> Vec<(usize, usize, u64)> {
        let parts = self.parts.iter().zip(&self.ends);
        parts
            .map(|(part, end)| (part.start, part.end, *end))
            .collect()
    }

    /// The parts of a whole read of `total` milliseconds that was kept. With no parts, or with
    /// ones that do not fit the text and the sound, every word takes the same time.
    pub fn of_kept(text: &str, kept: &[(usize, usize, u64)], total: u64) -> Self {
        let rest = |end: usize| text.get(end..).is_some_and(|rest| rest.trim().is_empty());
        let fits = kept
            .last()
            .is_some_and(|last| last.2.abs_diff(total) < 1_000 && rest(last.1))
            && kept
                .iter()
                .all(|(start, end, _)| start < end && text.get(*start..*end).is_some())
            && kept
                .windows(2)
                .all(|two| two[0].1 <= two[1].0 && two[0].2 <= two[1].2);
        let (parts, ends) = if fits {
            kept.iter()
                .map(|(start, end, ms)| (*start..*end, *ms))
                .unzip()
        } else {
            let parts = chunk_ranges(text);
            let bytes: usize = parts.iter().map(|part| part.len()).sum();
            let mut before = 0;
            let ends = parts
                .iter()
                .map(|part| {
                    before += part.len();
                    total * before as u64 / bytes.max(1) as u64
                })
                .collect();
            (parts, ends)
        };
        Self {
            parts,
            ends,
            whole: true,
            sentences: sentence_ranges(text),
        }
    }

    /// Where the sentence that sounds at `ms` starts.
    pub fn sentence_start(&self, ms: u64, speed: f32) -> usize {
        self.sentence_of(self.byte_at(ms, speed))
            .map_or(0, |at| self.sentences[at].start)
    }

    /// The parts that have sound.
    pub fn spoken(&self) -> usize {
        self.ends.len()
    }

    /// The sound of part `done`, counted from 1, now ends at `ms`.
    fn made(&mut self, done: usize, ms: u64) {
        // A part with no sound of its own ends where the one before it does.
        let before = self.ends.last().copied().unwrap_or(0);
        while self.ends.len() + 1 < done {
            self.ends.push(before);
        }
        self.ends.truncate(done);
        if self.ends.len() == done {
            self.ends.pop();
        }
        self.ends.push(ms);
    }

    /// No more sound comes. A part that got none, such as one of only signs, ends where the sound
    /// before it does, so every part has an end.
    fn finish(&mut self) {
        let last = self.ends.last().copied().unwrap_or(0);
        self.ends.resize(self.parts.len(), last);
        self.whole = true;
    }

    fn start_of(&self, part: usize) -> u64 {
        part.checked_sub(1).map_or(0, |before| self.ends[before])
    }

    /// The end of a part that has sound. The last one may still grow, so it is at least as long as
    /// its text usually takes.
    fn end_of(&self, part: usize, speed: f32) -> u64 {
        let end = self.ends[part];
        if part + 1 < self.ends.len() || self.whole {
            return end;
        }
        let usual = self.parts[part].len() as f64 * self.pace(speed);
        end.max(self.start_of(part) + usual as u64)
    }

    /// Milliseconds for each byte, from the parts that are whole.
    fn pace(&self, speed: f32) -> f64 {
        let whole = self.ends.len().saturating_sub(1);
        let bytes: usize = self.parts[..whole].iter().map(|part| part.len()).sum();
        if bytes == 0 {
            MS_PER_BYTE / f64::from(speed.max(0.1))
        } else {
            self.ends[whole - 1] as f64 / bytes as f64
        }
    }

    /// The length of the whole read.
    fn total_ms(&self, speed: f32) -> u64 {
        let Some(last) = self.ends.len().checked_sub(1) else {
            return 0;
        };
        let rest: usize = self.parts[last + 1..].iter().map(|part| part.len()).sum();
        self.end_of(last, speed) + (rest as f64 * self.pace(speed)) as u64
    }

    /// The word that sounds at `ms`: its part, and in it the place by the share of the time.
    fn byte_at(&self, ms: u64, speed: f32) -> usize {
        let Some(last) = self.ends.len().checked_sub(1) else {
            return 0;
        };
        let part = self.ends.partition_point(|end| *end <= ms).min(last);
        let (start, end) = (self.start_of(part), self.end_of(part, speed));
        // A last part with no sound is over as soon as it is reached.
        let share = if end > start {
            ms.saturating_sub(start) as f64 / (end - start) as f64
        } else {
            1.0
        };
        let bytes = &self.parts[part];
        bytes.start + ((bytes.len() as f64 * share.min(1.0)) as usize).min(bytes.len() - 1)
    }

    /// When the word at `byte` sounds, or `None` while that part is not whole.
    pub fn time_of(&self, byte: usize) -> Option<u64> {
        let part = self.parts.iter().position(|part| byte < part.end)?;
        if part + 1 >= self.ends.len() && !self.whole {
            return None;
        }
        let (start, end) = (self.start_of(part), self.ends[part]);
        let bytes = &self.parts[part];
        let share = byte.saturating_sub(bytes.start) as f64 / bytes.len().max(1) as f64;
        Some(start + (end.saturating_sub(start) as f64 * share) as u64)
    }

    fn sentence_of(&self, byte: usize) -> Option<usize> {
        let at = self.sentences.partition_point(|each| each.end <= byte);
        (!self.sentences.is_empty()).then(|| at.min(self.sentences.len() - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "One short line to begin with, so the voice starts at once here. \
        Then a second sentence follows it. And a third one ends the text.";

    /// The pieces of [`TEXT`], each byte 10 ms long.
    fn spoken(parts: usize) -> Pieces {
        let mut pieces = Pieces::of(TEXT);
        let mut ms = 0;
        for part in 0..parts.min(pieces.parts.len()) {
            ms += pieces.parts[part].len() as u64 * 10;
            pieces.made(part + 1, ms);
        }
        if parts >= pieces.parts.len() {
            pieces.finish();
        }
        pieces
    }

    #[test]
    fn a_word_and_its_time_lead_to_each_other() {
        let pieces = spoken(usize::MAX);
        assert!(pieces.parts.len() > 1);
        for byte in (0..TEXT.len()).step_by(7) {
            let Some(ms) = pieces.time_of(byte) else {
                panic!("byte {byte} has no time");
            };
            let back = pieces.byte_at(ms, 1.0);
            assert!(back.abs_diff(byte) <= 2, "{byte} came back as {back}");
        }
        assert_eq!(pieces.sentence_of(pieces.byte_at(0, 1.0)), Some(0));
        let end = pieces.total_ms(1.0);
        assert_eq!(pieces.sentence_of(pieces.byte_at(end, 1.0)), Some(2));
    }

    #[test]
    fn the_length_is_estimated_from_the_parts_that_are_made() {
        assert_eq!(spoken(0).total_ms(1.0), 0);
        // One whole part, and the first sound of the next one.
        let (mut some, all) = (spoken(1), spoken(usize::MAX));
        some.made(2, some.ends[0] + 10);
        let (guess, real) = (some.total_ms(1.0), all.total_ms(1.0));
        assert!(guess.abs_diff(real) < real / 3, "{guess} for {real}");
        let some = spoken(1);
        assert_eq!(some.time_of(TEXT.len() - 1), None, "not made yet");
    }

    #[test]
    fn a_part_that_arrives_in_bits_keeps_one_end() {
        let mut pieces = Pieces::of(TEXT);
        for ms in [100, 250, 400] {
            pieces.made(1, ms);
        }
        assert_eq!(pieces.ends, [400]);
        pieces.made(2, 500);
        assert_eq!(pieces.ends, [400, 500]);
    }

    #[test]
    fn parts_at_the_end_with_no_sound_have_a_place() {
        // The voice says nothing for the last part, then for no part at all.
        let parts = Pieces::of(TEXT).parts.len();
        assert!(parts > 1);
        for heard in [parts - 1, 0] {
            let mut pieces = spoken(heard);
            pieces.finish();
            let total = pieces.ends.last().copied().unwrap();
            assert_eq!(pieces.ends.len(), parts);
            assert_eq!(pieces.total_ms(1.0), total);
            for byte in 0..TEXT.len() {
                assert!(pieces.time_of(byte).is_some_and(|ms| ms <= total), "{byte}");
            }
            assert_eq!(pieces.time_of(TEXT.len() - 1), Some(total));
            assert_eq!(pieces.sentence_of(pieces.byte_at(total, 1.0)), Some(2));
            let again = Pieces::of_kept(TEXT, &pieces.kept(), total);
            assert_eq!((again.parts, again.ends), (pieces.parts, pieces.ends));
        }
    }

    #[test]
    fn a_kept_read_knows_its_words_again() {
        let pieces = spoken(usize::MAX);
        let total = *pieces.ends.last().unwrap();
        let again = Pieces::of_kept(TEXT, &pieces.kept(), total);
        assert_eq!(again.parts, pieces.parts);
        assert_eq!(again.ends, pieces.ends);
        // Parts of another text, or none, give way to an even pace.
        for wrong in [
            vec![],
            vec![(0, TEXT.len() + 5, total)],
            vec![(0, 4, total / 2)],
        ] {
            let even = Pieces::of_kept(TEXT, &wrong, total);
            assert_eq!(even.ends.last(), Some(&total));
            assert_eq!(even.parts.last().unwrap().end, TEXT.len());
        }
    }

    #[test]
    fn a_cut_keeps_the_sound_before_it_and_speaks_the_rest_anew() {
        let pieces = spoken(usize::MAX);
        let byte = pieces.sentences[1].start;
        let ms = pieces.time_of(byte).unwrap();
        let cut = pieces.cut(TEXT, byte, ms);
        assert_eq!(cut.ends.last(), Some(&ms));
        assert!(cut.spoken() < cut.parts.len());
        assert_eq!(cut.parts[cut.spoken()].start, byte);
        assert_eq!(cut.parts.last().unwrap().end, TEXT.len());
        assert_eq!(pieces.cut(TEXT, 0, 0).spoken(), 0, "from the start");
    }
}
