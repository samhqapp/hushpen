//! Stop-to-text of a paired host or this computer, as a dictation sees it (#115).
//!
//! Start a disposable host with Nano and S1-mini, then pipe a fresh `hushpen-host pair --json`
//! offer to `cargo test -p hushpen-host --release --test stop_delay -- --ignored --nocapture`.
//! Or set `HUSHPEN_BENCH_MODELS`, `HUSHPEN_BENCH_ASR` and `HUSHPEN_BENCH_LLM` to time the
//! workers on this computer instead.
//! `HUSHPEN_BENCH_WAVS` lists 16 kHz mono 16-bit WAVs (`:`-separated, default the short fixture),
//! `HUSHPEN_BENCH_RUNS` the timed runs per WAV after one warm-up (default 20). Each run plays the
//! WAV into a growing file in real time, as the microphone does, then stops and times the
//! transcript and its cleanup. The host log's `LIVE_TAIL` lines give the host's share of the wait.

use hushpen_core::llm_prompt::{Profile, PromptFamily, Target, Tuned, cleanup_prompt};
use hushpen_engine::Link;
use hushpen_engine::{
    ChildSpec, EngineClient, EngineLog, JobOutcome, LlmClient, LlmOutcome, LlmSpec, LlmWork,
    LoadSpec, RemoteSpec, Timing, TranscribeSpec,
};
use hushpen_remote::{Identity, PairOffer, RemoteStream, Resolver, WorkerKind};
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(180);

fn median_p95(mut values: Vec<f64>) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.95))
}

/// The workers on this computer, as the app runs them, when `HUSHPEN_BENCH_MODELS` names the
/// models folder and `HUSHPEN_BENCH_ASR` and `HUSHPEN_BENCH_LLM` the worker programs.
fn local() -> Option<(Link, Link, PathBuf)> {
    let models = PathBuf::from(std::env::var_os("HUSHPEN_BENCH_MODELS")?);
    let child = |name| {
        Link::Child(ChildSpec {
            program: std::env::var_os(name).expect(name).into(),
            args: Vec::new(),
        })
    };
    Some((
        child("HUSHPEN_BENCH_ASR"),
        child("HUSHPEN_BENCH_LLM"),
        models,
    ))
}

#[test]
#[ignore = "a measurement, not a check: needs a disposable host and its pairing offer on stdin"]
fn stop_to_text() {
    let (speech, cleanup, models, address) = match local() {
        Some((speech, cleanup, models)) => (speech, cleanup, models, "local".to_owned()),
        None => {
            let (speech, cleanup, address) = paired();
            (speech, cleanup, PathBuf::new(), address)
        }
    };
    bench(speech, cleanup, &models, &address);
}

/// Pairs with the offer on stdin and opens one link per worker.
fn paired() -> (Link, Link, String) {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).unwrap();
    let offer: serde_json::Value = serde_json::from_str(&input).unwrap();
    let offer = PairOffer::from_bootstrap(offer["offer"].as_str().unwrap()).unwrap();
    let resolver = Resolver::default();
    let identity = Identity::generate().unwrap();
    let address = format!("{}:{}", offer.host, offer.port);
    let pin = offer.public_key;
    drop(
        RemoteStream::connect(
            address.clone(),
            &identity,
            pin,
            Some(&offer),
            Duration::from_secs(5),
            &resolver,
        )
        .unwrap(),
    );
    let link = |kind| {
        let stream = RemoteStream::connect(
            address.clone(),
            &identity,
            pin,
            None,
            Duration::from_secs(5),
            &resolver,
        )
        .unwrap()
        .stream;
        Link::Remote(RemoteSpec::new(stream, kind))
    };
    (link(WorkerKind::Speech), link(WorkerKind::Cleanup), address)
}

fn bench(speech: Link, cleanup_link: Link, models: &std::path::Path, address: &str) {
    let engine = EngineClient::start_link(speech, Timing::default(), EngineLog::discard());
    // A host takes bare model names; a local worker takes paths.
    let model = |folder: &str, name: &str| {
        if models.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            models.join(folder).join(name)
        }
    };
    let mut cleanup = LlmSpec::new(model("llm", "s1-mini.gguf"));
    cleanup.gpu = true;
    engine
        .load_model(LoadSpec {
            path: model("whisper", "cohere-transcribe-2-nano-q8_0.gguf"),
            gpu: true,
            threads: 4,
            idle: cleanup.idle,
            keep: true,
        })
        .wait_timeout(WAIT)
        .expect("speech load timeout")
        .unwrap();
    // The app's own cleanup timing: the worker gets 60 s to come up, not the speech default.
    let llm = LlmClient::start_link(cleanup_link, Timing::llm(), EngineLog::discard());
    llm.load_model(cleanup)
        .wait_timeout(WAIT)
        .expect("cleanup load timeout")
        .unwrap();
    let system = cleanup_prompt(
        Target::Local(PromptFamily::S1Mini),
        &Tuned::built_in(Profile::General),
        &[],
    )
    .job_system();
    let runs: usize = std::env::var("HUSHPEN_BENCH_RUNS").map_or(20, |runs| {
        runs.parse().expect("HUSHPEN_BENCH_RUNS is a number")
    });
    let wavs = std::env::var("HUSHPEN_BENCH_WAVS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../hushpen-engine/tests/fixtures/speech-short.wav"
        )
        .into()
    });
    let temp = tempfile::tempdir().unwrap();
    for wav in wavs.split(':').map(PathBuf::from) {
        let samples: Vec<i16> = hound::WavReader::open(&wav)
            .unwrap()
            .into_samples()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut rows: [Vec<f64>; 4] = Default::default();
        for run in 0..=runs {
            let path = temp.path().join(format!("live-{run}.wav"));
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 16_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer =
                hound::WavWriter::new(BufWriter::new(std::fs::File::create(&path).unwrap()), spec)
                    .unwrap();
            writer.flush().unwrap();
            let job = engine.transcribe_live(
                TranscribeSpec {
                    wav_path: path,
                    language: Some("en".into()),
                    prompt: None,
                },
                Arc::new(|_| {}),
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
            let speech = stop.elapsed();
            assert!(!done.text.trim().is_empty());
            let started = Instant::now();
            let LlmOutcome::Done(clean) = llm
                .run(LlmWork::Cleanup {
                    system: system.clone(),
                    user: done.text.clone(),
                    max_tokens: 512,
                    limit_reply: true,
                })
                .wait_timeout(WAIT)
                .unwrap()
            else {
                panic!("cleanup failed")
            };
            let cleaned = started.elapsed();
            assert!(!clean.text.trim().is_empty());
            if run > 0 {
                let ms = |at: Duration| at.as_secs_f64() * 1000.0;
                rows[0].push(ms(speech));
                rows[1].push(done.decode_ms as f64);
                rows[2].push(ms(cleaned));
                rows[3].push(clean.stats.ms as f64);
            }
        }
        let name = wav.file_name().unwrap().to_string_lossy();
        for (label, values) in [
            "speech after stop",
            "speech compute",
            "cleanup",
            "cleanup compute",
        ]
        .into_iter()
        .zip(rows)
        {
            let (median, p95) = median_p95(values);
            println!("BENCH {address} {name} {label}: median {median:.1} ms, p95 {p95:.1} ms");
        }
    }
    engine.shutdown();
    llm.shutdown();
}
