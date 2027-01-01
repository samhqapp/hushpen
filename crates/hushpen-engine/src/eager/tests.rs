use super::*;
use crate::asr::Segment;
use std::cell::RefCell;
use std::time::{Duration, Instant};

fn samples(source: &mut dyn PcmSource) -> Result<Vec<f32>, EngineError> {
    let mut pcm = Vec::new();
    while source.read(&mut pcm)? {}
    Ok(pcm)
}

type DecodeSamples<'a> =
    dyn FnMut(&[f32], &TranscribeOptions) -> Result<Transcript, EngineError> + 'a;

/// Eager dictation with the usual 5 s parts and a real clock.
fn transcribe(
    source: &mut dyn PcmSource,
    options: &TranscribeOptions,
    cancel: &CancelFlag,
    partial: &mut dyn FnMut(&str),
    detect: &mut Detector,
    decode: &mut DecodeSamples,
) -> Result<Transcript, EngineError> {
    let started = Instant::now();
    super::transcribe(
        source,
        options,
        cancel,
        partial,
        detect,
        &mut |part, options| decode(&samples(part)?, options),
        &mut |_| {},
        MIN_PART,
        &|| started.elapsed(),
    )
}

/// Loud noise for speech, near zero for a pause.
fn audio(plan: &[(bool, f32)]) -> Vec<f32> {
    let mut pcm = Vec::new();
    for &(speech, seconds) in plan {
        let n = (seconds * RATE as f32) as usize;
        pcm.extend((0..n).map(|i| {
            let wave = ((i * 7919) % 200) as f32 / 100.0 - 1.0;
            if speech { 0.3 * wave } else { 0.001 * wave }
        }));
    }
    pcm
}

/// A detector that hears speech where the frame is loud, like Silero on clean audio.
fn loudness(pcm: &[f32]) -> Option<Vec<f32>> {
    Some(
        pcm.chunks(FRAME)
            .map(|frame| {
                let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
                if rms > 0.05 { 0.9 } else { 0.1 }
            })
            .collect(),
    )
}

/// A recording that grows by 100 ms per read, as the microphone writes it.
struct Growing<'a> {
    pcm: &'a [f32],
    at: usize,
}

impl PcmSource for Growing<'_> {
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
        if self.at >= self.pcm.len() {
            return Ok(false);
        }
        let end = (self.at + RATE / 10).min(self.pcm.len());
        out.extend_from_slice(&self.pcm[self.at..end]);
        self.at = end;
        Ok(true)
    }

    fn fraction_read(&self) -> f32 {
        0.0
    }
}

fn said(text: &str, samples: usize) -> Transcript {
    Transcript {
        text: text.into(),
        language: "en".into(),
        segments: vec![Segment {
            start_ms: 0,
            end_ms: (samples * 1000 / RATE) as u64,
            text: text.into(),
        }],
    }
}

/// Runs a dictation and returns the text and each part's sample range.
fn run(pcm: &[f32], mut wait: impl FnMut(usize)) -> (Transcript, Vec<Range<usize>>) {
    let parts = RefCell::new(Vec::<Range<usize>>::new());
    let result = transcribe(
        &mut Growing { pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| {
            // Each part starts where the last ended and holds the same samples as the recording.
            let start = parts.borrow().last().map_or(0, |last| last.end);
            assert_eq!(part, &pcm[start..start + part.len()]);
            let index = parts.borrow().len();
            parts.borrow_mut().push(start..start + part.len());
            wait(index);
            Ok(said(&format!("part{index}"), part.len()))
        },
    )
    .unwrap();
    (result, parts.into_inner())
}

#[test]
fn a_cut_lands_only_inside_a_pause_and_every_sample_is_in_one_part() {
    // 6 s of speech, a 1 s pause, 3 s of speech.
    let pcm = audio(&[(true, 6.0), (false, 1.0), (true, 3.0)]);
    let (_, parts) = run(&pcm, |_| {});
    assert_eq!(parts.len(), 2, "{parts:?}");
    let cut = parts[0].end;
    // At least 100 ms of quiet on each side of the cut.
    assert!(
        (6 * RATE + RATE / 10..7 * RATE - RATE / 10).contains(&cut),
        "cut at {cut}"
    );
    assert_eq!(parts[0].start, 0);
    assert_eq!(parts[1], cut..pcm.len(), "no gap and no overlap");
}

#[test]
fn a_short_pause_or_a_short_dictation_is_never_cut() {
    let short_pause = audio(&[(true, 6.0), (false, 0.4), (true, 3.0)]);
    assert_eq!(run(&short_pause, |_| {}).1.len(), 1);
    let short = audio(&[(true, 3.0), (false, 1.0), (true, 1.0)]);
    let parts = run(&short, |_| {}).1;
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert_eq!(parts[0], 0..short.len());
}

#[test]
fn silence_before_any_speech_is_not_a_cut() {
    let pcm = audio(&[(false, 7.0), (true, 2.0)]);
    let parts = run(&pcm, |_| {}).1;
    assert_eq!(parts.len(), 1, "{parts:?}");
}

#[test]
fn a_long_part_takes_a_shorter_pause() {
    let pcm = audio(&[(true, 21.0), (false, 0.4), (true, 2.0)]);
    let (_, parts) = run(&pcm, |_| {});
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!((21 * RATE..21 * RATE + 2 * RATE / 5).contains(&parts[0].end));
}

/// Parts run one at a time on the same engine, so a slow first part still comes first: the
/// second cannot start, let alone finish, before it.
#[test]
fn text_keeps_spoken_order_when_the_first_part_is_slow() {
    let pcm = audio(&[
        (true, 6.0),
        (false, 1.0),
        (true, 6.0),
        (false, 1.0),
        (true, 2.0),
    ]);
    let (result, parts) = run(&pcm, |index| {
        if index == 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    assert_eq!(parts.len(), 3);
    assert_eq!(result.text, "part0 part1 part2");
    let starts: Vec<u64> = result.segments.iter().map(|s| s.start_ms).collect();
    assert!(starts.is_sorted(), "{starts:?}");
    assert_eq!(starts[1], (parts[1].start * 1000 / RATE) as u64);
}

#[test]
fn parts_after_the_first_keep_its_language() {
    let pcm = audio(&[(true, 6.0), (false, 1.0), (true, 2.0)]);
    let asked = RefCell::new(Vec::new());
    transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions {
            language: Some("auto:en,de".into()),
            ..Default::default()
        },
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, options| {
            asked.borrow_mut().push(options.language.clone());
            let mut said = said("words", part.len());
            said.language = "de".into();
            Ok(said)
        },
    )
    .unwrap();
    assert_eq!(
        asked.into_inner(),
        [Some("auto:en,de".into()), Some("de".into())]
    );
}

/// A part the model reads as empty is not dropped: its audio goes again with the next part.
#[test]
fn a_part_with_no_words_is_decoded_again_with_the_next() {
    let pcm = audio(&[
        (true, 6.0),
        (false, 1.0),
        (true, 6.0),
        (false, 1.0),
        (true, 2.0),
    ]);
    let mut lengths = Vec::new();
    let result = transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| {
            lengths.push(part.len());
            let text = if lengths.len() == 1 { "" } else { "words" };
            Ok(said(text, part.len()))
        },
    )
    .unwrap();
    // Every decode before the last starts at sample 0 again, so the second covers the first.
    assert!(lengths[1] > lengths[0], "{lengths:?}");
    assert_eq!(
        lengths.iter().skip(1).sum::<usize>(),
        pcm.len(),
        "{lengths:?}"
    );
    assert_eq!(result.text, "words words");
}

/// Like Parakeet on the 3 minute bench: a quiet talk, 0.8 s of digital silence, then a talk 12 dB
/// louder. A part that starts less than 5 s before that silence reads as empty; with a longer
/// lead-in the same audio reads fine. The part over the join must still come back with words.
#[test]
fn a_part_over_a_silent_join_and_a_level_jump_is_not_lost() {
    let mut pcm = Vec::new();
    for (amplitude, seconds) in [(0.1, 6.0), (0.001, 1.0), (0.1, 3.0), (0.0, 0.8)] {
        pcm.extend(
            audio(&[(true, seconds)])
                .iter()
                .map(|s| s / 0.3 * amplitude),
        );
    }
    pcm.extend(
        audio(&[(true, 6.0), (false, 1.0), (true, 2.0)])
            .iter()
            .map(|s| s / 0.3 * 0.4),
    );
    // One word a second, none when the silent join comes less than 5 s into the part.
    let parakeet = |part: &[f32]| {
        let zeros = part
            .windows(RATE / 2)
            .position(|w| w.iter().all(|&s| s == 0.0));
        let words = if zeros.is_some_and(|at| at < 5 * RATE) {
            0
        } else {
            part.len() / RATE
        };
        vec!["word"; words].join(" ")
    };
    let result = transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| Ok(said(&parakeet(part), part.len())),
    )
    .unwrap();
    // The parts' segments run end to end over the whole recording, and none is empty.
    let mut at = 0;
    for segment in &result.segments {
        assert_eq!(segment.start_ms, at, "{result:?}");
        assert!(!segment.text.is_empty(), "{result:?}");
        at = segment.end_ms;
    }
    assert_eq!(at, (pcm.len() * 1000 / RATE) as u64, "{result:?}");
}

/// Like Parakeet on the 3 minute bench: a short part comes back with only its first sentence.
/// It is decoded again with the part before it, so no second of speech is left without a word.
#[test]
fn a_part_that_drops_its_last_sentence_is_read_again() {
    let pcm = audio(&[
        (true, 10.0),
        (false, 1.0),
        (true, 6.0),
        (false, 1.0),
        (true, 3.0),
    ]);
    // One word a second; a part under 8 s gives only its first 3.
    let mut decode = |part: &[f32], _: &TranscribeOptions| {
        let seconds = part.len() / RATE;
        let words = if seconds < 8 { seconds.min(3) } else { seconds };
        let segments: Vec<Segment> = (0..words as u64)
            .map(|s| Segment {
                start_ms: s * 1000,
                end_ms: s * 1000 + 1000,
                text: "word".into(),
            })
            .collect();
        Ok(Transcript {
            text: vec!["word"; words].join(" "),
            language: "en".into(),
            segments,
        })
    };
    let result = transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut decode,
    )
    .unwrap();
    // A word in every second of the first 17 s, where the two longer talks are.
    for second in 0..17 {
        let ms = second * 1000;
        assert!(
            result
                .segments
                .iter()
                .any(|w| w.start_ms <= ms && ms < w.end_ms),
            "no word at {second} s: {result:?}"
        );
    }
}

/// A model that never gives words (or a detector that hears noise as speech) must not make
/// every cut decode the whole recording again.
#[test]
fn retries_never_decode_the_recording_again_and_again() {
    let plan: Vec<(bool, f32)> = (0..12).flat_map(|_| [(true, 6.0), (false, 1.0)]).collect();
    let pcm = audio(&plan);
    let mut decoded = 0;
    transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| {
            decoded += part.len();
            Ok(said("", part.len()))
        },
    )
    .unwrap();
    assert!(
        // Each part at most once alone and once with the part before it, plus the first parts
        // up to the retry limit; with no limit this grows with the square of the length.
        decoded <= 4 * pcm.len(),
        "decoded {decoded} of {}",
        pcm.len()
    );
}

/// Whisper pads every part to a 30 s block, so short parts would each cost a full block.
#[test]
fn whisper_parts_about_fill_its_30_s_block() {
    let plan: Vec<(bool, f32)> = (0..10).flat_map(|_| [(true, 6.0), (false, 1.0)]).collect();
    let pcm = audio(&plan);
    let mut lengths = Vec::new();
    super::transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| {
            let part = samples(part)?;
            lengths.push(part.len());
            Ok(said("words", part.len()))
        },
        &mut |_| {},
        WHISPER_PART,
        &|| Duration::ZERO,
    )
    .unwrap();
    assert!(lengths.len() >= 2, "{lengths:?}");
    let (last, cut) = lengths.split_last().unwrap();
    assert!(
        cut.iter().all(|&len| (27 * RATE..30 * RATE).contains(&len)),
        "{lengths:?}"
    );
    assert!(*last > 0);
}

/// A model that reads slower than the user talks would add to the wait with every part, so
/// it stops cutting and reads the rest in one piece at the end.
#[test]
fn a_model_slower_than_real_time_reads_the_rest_in_one_piece() {
    let plan: Vec<(bool, f32)> = (0..6).flat_map(|_| [(true, 6.0), (false, 1.0)]).collect();
    let pcm = audio(&plan);
    let now = std::cell::Cell::new(Duration::ZERO);
    let mut lengths = Vec::new();
    super::transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| {
            let part = samples(part)?;
            // Two seconds of reading for each second of talk.
            now.set(now.get() + Duration::from_secs_f64(2.0 * part.len() as f64 / RATE as f64));
            lengths.push(part.len());
            Ok(said("words", part.len()))
        },
        &mut |_| {},
        MIN_PART,
        &|| now.get(),
    )
    .unwrap();
    assert_eq!(lengths.len(), 2, "{lengths:?}");
    assert_eq!(lengths.iter().sum::<usize>(), pcm.len(), "{lengths:?}");
}

#[test]
fn a_long_unbroken_part_streams_the_prefix_and_tail_once() {
    let pcm = audio(&[(true, 125.0)]);
    let mut reads = 0;
    let mut at = 0;
    let result = super::transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut |_| None,
        &mut |source, _| {
            let mut chunk = Vec::new();
            loop {
                chunk.clear();
                let more = source.read(&mut chunk)?;
                assert!(chunk.len() <= crate::windows::WINDOW);
                assert_eq!(chunk, &pcm[at..at + chunk.len()]);
                at += chunk.len();
                reads += 1;
                if !more {
                    break;
                }
            }
            Ok(said("all", at))
        },
        &mut |_| {},
        MIN_PART,
        &|| Duration::ZERO,
    )
    .unwrap();
    assert!(reads > 1);
    assert_eq!(at, pcm.len());
    assert_eq!(result.segments[0].end_ms, 125_000);
}

#[test]
fn after_discarding_old_audio_a_retry_keeps_absolute_times_and_the_previous_part() {
    struct Bounded<'a>(Growing<'a>);
    impl PcmSource for Bounded<'_> {
        fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
            assert!(out.len() <= RETRY_MAX, "kept {} samples", out.len());
            self.0.read(out)
        }

        fn fraction_read(&self) -> f32 {
            self.0.fraction_read()
        }
    }

    let plan: Vec<_> = (0..10).flat_map(|_| [(true, 6.0), (false, 1.0)]).collect();
    let pcm = audio(&plan);
    let mut calls = 0;
    let result = transcribe(
        &mut Bounded(Growing { pcm: &pcm, at: 0 }),
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut loudness,
        &mut |part, _| {
            calls += 1;
            let text = match calls {
                8 => "",
                9 => {
                    assert!((13 * RATE..15 * RATE).contains(&part.len()));
                    "seven eight"
                }
                _ => "word",
            };
            Ok(said(text, part.len()))
        },
    )
    .unwrap();
    let merged = &result.segments[6];
    assert_eq!(merged.text, "seven eight");
    assert!((41_000..42_000).contains(&merged.start_ms));
    assert!((55_000..56_000).contains(&merged.end_ms));
    assert!(result.segments.last().unwrap().end_ms.abs_diff(70_000) <= 1);
}

#[test]
fn without_a_detector_the_dictation_is_one_part() {
    let pcm = audio(&[(true, 6.0), (false, 1.0), (true, 3.0)]);
    let mut calls = 0;
    let result = transcribe(
        &mut Growing { pcm: &pcm, at: 0 },
        &TranscribeOptions::default(),
        &CancelFlag::new(),
        &mut |_| {},
        &mut |_| None,
        &mut |part, _| {
            calls += 1;
            Ok(said("whole", part.len()))
        },
    )
    .unwrap();
    assert_eq!((calls, result.text.as_str()), (1, "whole"));
}

#[test]
fn eager_cuts_with_the_detector_the_engine_was_given() {
    let bundled = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .join(hushpen_core::catalog::VAD_FILE);
    let dir = tempfile::tempdir().unwrap();
    let supplied = dir.path().join("phone-detector.bin");
    std::fs::copy(bundled, &supplied).unwrap();
    assert!(silero(supplied.to_str()).is_some());
    // A supplied file that is gone must not quietly fall back to one beside the program.
    let missing = dir.path().join("missing.bin");
    assert!(silero(missing.to_str()).is_none());
    assert!(silero(None).is_some());
}
