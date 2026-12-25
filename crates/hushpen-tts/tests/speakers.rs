//! Heavy integration test: the real speaker model on real recordings of several people.
//!
//! `HUSHPEN_TEST_SPEAKERS_DIR` holds `speakers.gguf` and recordings (16 kHz mono) whose name starts
//! with the number of people in them, such as `4-meeting.wav`. The folder of the transcribe.cpp
//! library is `HUSHPEN_TTS_RUNTIME_DIR`. `HUSHPEN_TEST_SPEAKERS_TURNS` prints every turn.
#![cfg(feature = "heavy")]

use hushpen_tts::diarize::{Diarizer, SAMPLE_RATE};
use hushpen_tts::runtime;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn samples(path: &Path) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).unwrap();
    assert_eq!(reader.spec().sample_rate as usize, SAMPLE_RATE);
    reader
        .samples::<i16>()
        .map(|sample| f32::from(sample.unwrap()) / 32_768.0)
        .collect()
}

#[test]
fn every_person_in_a_recording_gets_a_label() {
    let dir = std::env::var_os("HUSHPEN_TEST_SPEAKERS_DIR")
        .map(PathBuf::from)
        .expect("set HUSHPEN_TEST_SPEAKERS_DIR to the speaker model and recordings");
    let mut diarizer =
        Diarizer::open(&runtime::speakers_path(), &dir.join("speakers.gguf"), 2).unwrap();
    let mut wrong = Vec::new();
    let mut heard = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(people) = name
            .strip_suffix(".wav")
            .and_then(|name| name.split('-').next()?.parse::<usize>().ok())
        else {
            continue;
        };
        heard += 1;
        let samples = samples(&path);
        let mut listen = |stop: bool| {
            let mut chunks = samples.chunks(4096);
            let mut last = 0.0;
            let started = Instant::now();
            let turns = diarizer
                .turns(
                    &mut |out| {
                        let chunk = chunks.next();
                        out.extend(chunk.unwrap_or_default());
                        Ok(chunk.is_some())
                    },
                    samples.len() as u64,
                    &mut |part| {
                        last = part;
                        !(stop && part > 0.05)
                    },
                )
                .unwrap();
            (turns, last, started.elapsed())
        };
        let (stopped, at, _) = listen(true);
        assert!(stopped.is_none() && at < 0.5, "a cancel at {at}");
        let (turns, last, took) = listen(false);
        let turns = turns.expect("a run after a cancel");
        let mut found: Vec<u32> = turns.iter().map(|turn| turn.speaker).collect();
        found.sort_unstable();
        found.dedup();
        println!(
            "{name}: {} of {people} people, {} turns, {:.1} s of sound in {took:.1?}",
            found.len(),
            turns.len(),
            samples.len() as f64 / SAMPLE_RATE as f64,
        );
        if std::env::var_os("HUSHPEN_TEST_SPEAKERS_TURNS").is_some() {
            for turn in &turns {
                println!(
                    "  {:7.1} {:7.1}  {}",
                    turn.start_ms as f64 / 1000.0,
                    turn.end_ms as f64 / 1000.0,
                    turn.speaker
                );
            }
        }
        assert!((last - 1.0).abs() < f32::EPSILON);
        assert!(
            turns
                .windows(2)
                .all(|pair| pair[0].start_ms <= pair[1].start_ms)
        );
        if found.len() != people {
            wrong.push(name);
        }
    }
    assert!(heard > 0, "no recordings in {}", dir.display());
    assert!(wrong.is_empty(), "wrong number of people: {wrong:?}");
}
