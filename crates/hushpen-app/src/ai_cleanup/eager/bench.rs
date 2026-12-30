//! Stop-to-text of a long dictation with eager cleanup on and off (#115).
//!
//! `HUSHPEN_BENCH_MODELS` names the models folder, `HUSHPEN_BENCH_ASR` and `HUSHPEN_BENCH_LLM`
//! the worker programs, `HUSHPEN_BENCH_WAV` a 16 kHz mono 16-bit WAV (its first
//! `HUSHPEN_BENCH_SECONDS`, default 60, are used), `HUSHPEN_BENCH_RUNS` the timed runs after one
//! warm-up (default 10). Each run plays the clip into a growing file in real time, feeding the
//! eager parts to eager cleanup as the app does, then times Stop to cleaned text both ways:
//! with the eager groups, and with the whole text cleaned after Stop.
//! `cargo test -p hushpen-app --release --lib stop_to_cleaned_text -- --ignored --nocapture`

use super::Eager;
use crate::ai_cleanup::{Cleaner, HostCleaner, Progress, run};
use crate::controller::CancelToken;
use hushpen_core::llm_prompt::{Profile, Tuned};
use hushpen_engine::{
    ChildSpec, EngineClient, EngineLog, JobOutcome, Link, LlmClient, LlmSpec, LoadSpec, Timing,
    TranscribeSpec,
};
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(300);

fn median_p95(mut values: Vec<f64>) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.95))
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

#[test]
#[ignore = "a measurement, not a check: needs the workers, the models and a long WAV"]
fn stop_to_cleaned_text() {
    let models = PathBuf::from(env("HUSHPEN_BENCH_MODELS"));
    let child = |name: &str| {
        Link::Child(ChildSpec {
            program: env(name).into(),
            args: Vec::new(),
        })
    };
    let engine = EngineClient::start_link(
        child("HUSHPEN_BENCH_ASR"),
        Timing::default(),
        EngineLog::discard(),
    );
    let mut spec = LlmSpec::new(models.join("llm/s1-mini.gguf"));
    spec.gpu = true;
    engine
        .load_model(LoadSpec {
            path: models.join("whisper/cohere-transcribe-2-nano-q8_0.gguf"),
            gpu: true,
            threads: 4,
            idle: spec.idle,
            keep: true,
        })
        .wait_timeout(WAIT)
        .expect("speech load timeout")
        .unwrap();
    let llm = LlmClient::start_link(
        child("HUSHPEN_BENCH_LLM"),
        Timing::llm(),
        EngineLog::discard(),
    );
    llm.load_model(spec.clone())
        .wait_timeout(WAIT)
        .expect("cleanup load timeout")
        .unwrap();
    let cleaner = || HostCleaner {
        client: llm.clone(),
        spec: spec.clone(),
        profile: Tuned::built_in(Profile::General),
        language: "en".into(),
        routed: false,
    };
    let seconds: usize = std::env::var("HUSHPEN_BENCH_SECONDS").map_or(60, |s| s.parse().unwrap());
    let runs: usize = std::env::var("HUSHPEN_BENCH_RUNS").map_or(10, |s| s.parse().unwrap());
    let mut samples: Vec<i16> = hound::WavReader::open(env("HUSHPEN_BENCH_WAV"))
        .unwrap()
        .into_samples()
        .collect::<Result<_, _>>()
        .unwrap();
    samples.truncate(seconds * 16_000);
    let temp = tempfile::tempdir().unwrap();
    let mut rows: [Vec<f64>; 3] = Default::default();
    for round in 0..=runs {
        let path = temp.path().join(format!("live-{round}.wav"));
        let wav = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer =
            hound::WavWriter::new(BufWriter::new(std::fs::File::create(&path).unwrap()), wav)
                .unwrap();
        writer.flush().unwrap();
        let eager = Arc::new(
            Eager::start(
                Box::new(cleaner()),
                Arc::new(|raw: &str| (raw.to_owned(), Vec::new())),
                Arc::new(|_| Duration::ZERO),
            )
            .unwrap(),
        );
        let feed = Arc::clone(&eager);
        let job = engine.transcribe_live(
            TranscribeSpec {
                wav_path: path,
                language: Some("en".into()),
                prompt: None,
            },
            Arc::new(move |text: String| feed.feed(&text)),
        );
        // 20 ms buffers like the microphone, flushed every second like the app's recorder.
        let began = Instant::now();
        for (index, chunk) in samples.chunks(320).enumerate() {
            for sample in chunk {
                writer.write_sample(*sample).unwrap();
            }
            if (index + 1) % 50 == 0 {
                writer.flush().unwrap();
            }
            let due = began + Duration::from_millis(20 * (index as u64 + 1));
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
        writer.finalize().unwrap();
        let stop = Instant::now();
        job.finish_live();
        let JobOutcome::Done(done) = job.wait_timeout(WAIT).unwrap() else {
            panic!("speech failed")
        };
        let raw = hushpen_core::transcript::strip_blank_markers(&done.text);
        let speech = stop.elapsed();
        let on = eager
            .finish(&raw)
            .expect("eager cleanup had no parts")
            .wait()
            .expect("eager cleanup stopped");
        let on_ms = stop.elapsed();
        assert!(on.text.is_some(), "eager cleanup failed: {}", on.code);
        // Off: the whole text goes to the model after Stop, as with the setting off.
        let whole_cleaner = cleaner();
        let whole = Instant::now();
        let off = run(
            Some(&whole_cleaner as &dyn Cleaner),
            &raw,
            &[],
            Duration::ZERO,
            &CancelToken::default(),
            &Progress::default(),
        )
        .unwrap();
        let off_ms = speech + whole.elapsed();
        assert!(off.text.is_some(), "whole cleanup failed: {}", off.code);
        if round > 0 {
            let ms = |at: Duration| at.as_secs_f64() * 1000.0;
            rows[0].push(ms(speech));
            rows[1].push(ms(on_ms));
            rows[2].push(ms(off_ms));
        }
        println!(
            "RUN {round}: {} chars, speech {speech:?}, eager on {on_ms:?}, off {off_ms:?}",
            raw.len()
        );
    }
    for (label, values) in [
        "speech after stop",
        "stop to text, eager on",
        "stop to text, eager off",
    ]
    .into_iter()
    .zip(rows)
    {
        let (median, p95) = median_p95(values);
        println!("BENCH {seconds} s {label}: median {median:.1} ms, p95 {p95:.1} ms");
    }
    engine.shutdown();
    llm.shutdown();
}
