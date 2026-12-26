//! Heavy integration tests: the real `hushpen-tts` process with the real Kokoro model,
//! sherpa-onnx, and ONNX Runtime, and with the real Phonon model.
//!
//! The Kokoro folder is `HUSHPEN_TEST_TTS_DIR`, or `$HUSHPEN_TEST_ASSETS/models/tts/<model id>`.
//! The library folder is `HUSHPEN_TTS_RUNTIME_DIR` (see `cargo xtask tts-runtime`).
//! The Phonon tests need no library, only the model in `HUSHPEN_TEST_PHONON_DIR` or in the test
//! assets: `cargo test -p hushpen-tts --features heavy --release --test it phonon`.
//! `HUSHPEN_TEST_THREADS` sets the thread count (default 2). With `HUSHPEN_TEST_WAV_DIR` the mix
//! test writes the audio of its voices and their blends there.
#![cfg(feature = "heavy")]

use hushpen_core::error;
use hushpen_core::kokoro::{
    FILES, MIX_DIR, MODEL_FILE, MODEL_ID, SAMPLE_RATE, VOICES_BYTES, VoiceMix,
};
use hushpen_core::phonon;
use hushpen_core::protocol::write_json;
use hushpen_core::tts_protocol::{
    TTS_PROTOCOL_VERSION, TtsEngine, TtsEvent, TtsRequest, read_event,
};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const EVENT_WAIT: Duration = Duration::from_secs(60);
const NUMBERS: &str = "Hushpen 2.0 costs $45.99 on 12 March 2025 at 3:30. Dr. Smith's iPhone \
runs macOS (GitHub's API), 50% off! The café opens on the 21st.";

fn model_dir() -> PathBuf {
    model_dir_of("HUSHPEN_TEST_TTS_DIR", MODEL_ID, MODEL_FILE)
}

fn model_dir_of(variable: &str, id: &str, file: &str) -> PathBuf {
    let dir = std::env::var_os(variable)
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HUSHPEN_TEST_ASSETS")
                .map(|root| PathBuf::from(root).join("models/tts").join(id))
        })
        .unwrap_or_else(|| panic!("set {variable} to the folder of {id}"));
    assert!(dir.join(file).is_file(), "{} has no model", dir.display());
    dir
}

fn threads() -> u32 {
    std::env::var("HUSHPEN_TEST_THREADS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2)
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    events: Receiver<TtsEvent>,
    stderr: Receiver<String>,
}

impl Worker {
    fn start() -> Self {
        Self::start_with(TtsEngine::Kokoro, &model_dir())
    }

    fn start_with(engine: TtsEngine, dir: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hushpen-tts"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start hushpen-tts");
        let stdin = child.stdin.take().expect("stdin");
        let mut stdout = child.stdout.take().expect("stdout");
        let stderr_pipe = child.stderr.take().expect("stderr");
        let (event_tx, events) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(Some(event)) = read_event(&mut stdout) {
                if event_tx.send(event).is_err() {
                    return;
                }
            }
        });
        let (stderr_tx, stderr) = mpsc::channel();
        thread::spawn(move || {
            for line in std::io::BufReader::new(stderr_pipe)
                .lines()
                .map_while(Result::ok)
            {
                let _ = stderr_tx.send(line);
            }
        });
        let mut worker = Self {
            child,
            stdin,
            events,
            stderr,
        };
        worker.send(&TtsRequest::Hello {
            protocol: TTS_PROTOCOL_VERSION,
        });
        assert!(matches!(worker.next(), TtsEvent::Ready { .. }));
        worker.send(&TtsRequest::LoadModel {
            dir: dir.to_string_lossy().into_owned(),
            engine,
            threads: threads(),
            idle_secs: 300,
        });
        assert!(matches!(worker.next(), TtsEvent::Loading { .. }));
        match worker.next() {
            TtsEvent::Loaded { model, ms } => {
                assert_eq!(Some(model.as_ref()), dir.file_name());
                eprintln!("load_ms={ms}");
            }
            other => panic!("expected loaded, got {other:?}"),
        }
        worker
    }

    fn send(&mut self, request: &TtsRequest) {
        write_json(&mut self.stdin, &request.to_json()).expect("write a request");
    }

    fn next(&mut self) -> TtsEvent {
        self.events
            .recv_timeout(EVENT_WAIT)
            .expect("an event from the worker")
    }

    fn speak(&mut self, job: u64, text: &str, voice: &str) {
        self.speak_with(job, text, Some(voice));
    }

    fn speak_with(&mut self, job: u64, text: &str, voice: Option<&str>) {
        self.send(&TtsRequest::Speak {
            job,
            text: text.into(),
            voice: voice.map(str::to_owned),
            speed: 1.0,
        });
    }

    /// The audio of `job` up to its end, and the end.
    fn spoken(&mut self, job: u64) -> (Vec<f32>, TtsEvent) {
        let mut samples = Vec::new();
        loop {
            match self.next() {
                TtsEvent::Audio {
                    job: from,
                    samples: piece,
                    ..
                } if from == job => samples.extend(piece),
                end => return (samples, end),
            }
        }
    }

    /// What the library wrote to stderr, apart from the notice ONNX Runtime prints for an ARM
    /// CPU it does not know, such as a Linux VM on Apple silicon.
    fn stderr_lines(&self) -> Vec<String> {
        self.stderr
            .try_iter()
            .filter(|line| !line.starts_with("onnxruntime cpuid_info warning"))
            .collect()
    }

    fn finish(mut self) {
        self.send(&TtsRequest::Shutdown);
        let status = self.child.wait().expect("the worker exits");
        assert!(status.success(), "{status}");
    }
}

#[test]
fn kokoro_short_texts_stay_finite_at_every_speed() {
    let mut worker = Worker::start();
    let mut job = 100;
    for voice in ["af_heart", "bm_george"] {
        for speed in [0.5, 1.0, 1.5, 2.0] {
            for text in ["Hello.", "Good morning."] {
                job += 1;
                worker.send(&TtsRequest::Speak {
                    job,
                    text: text.to_owned(),
                    voice: Some(voice.to_owned()),
                    speed,
                });
                let (samples, end) = worker.spoken(job);
                assert!(matches!(end, TtsEvent::Done { .. }), "{end:?}");
                assert!(
                    !samples.is_empty() && samples.iter().all(|sample| sample.is_finite()),
                    "{voice} at {speed}: audio must contain only finite samples"
                );
                assert!(
                    samples.iter().any(|sample| sample.abs() > 0.01),
                    "{voice} at {speed}: audio must not be silent"
                );
            }
        }
    }
    worker.finish();
}

#[test]
fn the_worker_speaks_every_word_and_streams_the_audio() {
    let mut worker = Worker::start();
    for (job, voice) in [(1, "af_heart"), (2, "bm_george")] {
        let started = Instant::now();
        worker.speak(job, NUMBERS, voice);
        let mut samples = Vec::new();
        let mut pieces = 0;
        let stats = loop {
            match worker.next() {
                TtsEvent::Audio {
                    job: from,
                    sample_rate,
                    samples: piece,
                } => {
                    assert_eq!((from, sample_rate), (job, SAMPLE_RATE));
                    samples.extend(piece);
                    pieces += 1;
                }
                TtsEvent::Done { job: from, stats } => {
                    assert_eq!(from, job);
                    break stats;
                }
                other => panic!("expected audio, got {other:?}"),
            }
        };
        let seconds = samples.len() as f64 / f64::from(SAMPLE_RATE);
        let peak = samples
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        let rtf = started.elapsed().as_secs_f64() / seconds;
        eprintln!("{voice}: {seconds:.1} s of audio in {pieces} pieces, rtf={rtf:.3}, {stats:?}");
        assert!(seconds > 5.0, "{seconds} s");
        assert!(peak > 0.05, "peak {peak}");
        assert!(pieces > 1, "the two sentences come as two pieces");
        assert!(stats.first_audio_ms < stats.ms);
    }
    let logged = worker.stderr_lines();
    assert!(logged.is_empty(), "the library logged: {logged:?}");
    worker.finish();
}

#[test]
fn the_runtime_check_loads_the_bundled_library() {
    let output = Command::new(env!("CARGO_BIN_EXE_hushpen-tts"))
        .arg("--check-runtime")
        .output()
        .expect("run hushpen-tts --check-runtime");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "sherpa-onnx 2.0.0\nonnxruntime 1.28.2"
    );
}

/// A model folder of links to the real files, so a mix file goes in a scratch `mixes` folder
/// next to it and never in the test assets.
fn linked_model(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("hushpen-tts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join(MODEL_ID);
    std::fs::create_dir_all(&dir).unwrap();
    for file in FILES {
        std::os::unix::fs::symlink(model_dir().join(file), dir.join(file)).unwrap();
    }
    dir
}

#[test]
fn blends_of_two_and_three_voices_speak_and_the_plain_voices_still_do() {
    let dir = linked_model("mix");
    let mut worker = Worker::start_with(TtsEngine::Kokoro, &dir);
    let mix = VoiceMix::new(&[("af_heart", 50), ("am_adam", 50)]).unwrap();
    let three = VoiceMix::new(&[("af_heart", 50), ("am_adam", 30), ("bf_emma", 20)]).unwrap();
    let text = "The quiet river carried seven paper boats past the old mill.";
    let mut spoken = Vec::new();
    for (job, voice) in [
        (1, "af_heart"),
        (2, "am_adam"),
        (3, mix.id().as_str()),
        (4, "af_heart"),
        (6, three.id().as_str()),
    ] {
        worker.speak(job, text, voice);
        let (samples, end) = worker.spoken(job);
        assert!(matches!(end, TtsEvent::Done { .. }), "{voice}: {end:?}");
        assert!(samples.len() > SAMPLE_RATE as usize, "{voice}: too short");
        assert!(samples.iter().all(|sample| sample.is_finite()), "{voice}");
        assert!(samples.iter().any(|sample| sample.abs() > 0.05), "{voice}");
        spoken.push(samples);
    }
    if let Some(out) = std::env::var_os("HUSHPEN_TEST_WAV_DIR") {
        let out = PathBuf::from(out);
        let names = ["a-af_heart", "b-am_adam", "mix-50", "a-again", "mix-three"];
        for (name, samples) in names.iter().zip(&spoken) {
            write_wav(&out.join(format!("{name}.wav")), samples);
        }
    }
    let file = dir.parent().unwrap().join(MIX_DIR).join(mix.file_name());
    assert_eq!(std::fs::metadata(&file).unwrap().len(), VOICES_BYTES as u64);
    // The vocoder adds noise, so two runs of one voice differ in their samples; the length
    // comes from the style vectors alone.
    assert_eq!(
        spoken[3].len(),
        spoken[0].len(),
        "a plain voice keeps its timing in the mix file"
    );
    worker.send(&TtsRequest::Speak {
        job: 5,
        text: text.into(),
        voice: Some("af_heart:50+af_heart:50".into()),
        speed: 1.0,
    });
    match worker.next() {
        TtsEvent::Error { job, code, .. } => {
            assert_eq!((job, code.as_str()), (Some(5), error::SPEECH_VOICE_MISSING));
        }
        other => panic!("expected the refusal, got {other:?}"),
    }
    worker.finish();
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

fn write_wav(path: &Path, samples: &[f32]) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut wav = hound::WavWriter::create(path, spec).expect("create the WAV");
    for sample in samples {
        wav.write_sample(*sample).expect("write a sample");
    }
    wav.finalize().expect("finish the WAV");
}

#[test]
fn cancel_stops_a_long_job_after_its_first_audio() {
    let mut worker = Worker::start();
    let text = "This is the first sentence of a long text. ".repeat(12);
    worker.speak(7, &text, "af_heart");
    assert!(matches!(worker.next(), TtsEvent::Audio { job: 7, .. }));
    let started = Instant::now();
    worker.send(&TtsRequest::Cancel { job: 7 });
    loop {
        match worker.next() {
            TtsEvent::Audio { job: 7, .. } => {}
            TtsEvent::Cancelled { job: 7 } => break,
            other => panic!("expected the cancel, got {other:?}"),
        }
    }
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "cancel took {:?}",
        started.elapsed()
    );
    worker.send(&TtsRequest::Ping);
    assert_eq!(worker.next(), TtsEvent::Pong);
    worker.finish();
}

/// The audio of a paragraph, as the app plays it: pieces of the worker joined end to end.
/// With `HUSHPEN_TEST_WAV_DIR` it is written as `paragraph.wav`, with the piece starts in
/// `paragraph-joins.txt`. The player side of a click-free reading is in hushpen-audio.
#[test]
fn a_paragraph_joins_its_pieces_in_silence_and_never_clips() {
    const PARAGRAPH: &str = "Hushpen reads this selected sentence out loud with the Kokoro \
voice. The quiet river carried seven paper boats past the old mill, and nobody noticed. Then the \
rain started, softly at first, and the children ran home laughing. It was Tuesday, the 21st of \
March, and the clock struck four.";
    let mut worker = Worker::start();
    worker.speak(1, PARAGRAPH, "af_heart");
    let mut samples = Vec::new();
    let mut joins = Vec::new();
    loop {
        match worker.next() {
            TtsEvent::Audio {
                sample_rate,
                samples: piece,
                ..
            } => {
                assert_eq!(sample_rate, SAMPLE_RATE);
                joins.push(samples.len());
                samples.extend(piece);
            }
            TtsEvent::Done { .. } => break,
            other => panic!("expected audio, got {other:?}"),
        }
    }
    eprintln!("{} samples in pieces from {joins:?}", samples.len());
    assert!(joins.len() > 1, "one piece for each sentence");
    let clipped = samples
        .iter()
        .filter(|sample| sample.abs() >= 0.999)
        .count();
    assert_eq!(clipped, 0, "samples at full scale crackle");
    // 5 ms on each side of a join: a piece that stops mid-sound pops when the next one starts.
    for &join in &joins {
        let around = &samples[join.saturating_sub(120)..(join + 120).min(samples.len())];
        let loudest = around
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            loudest < 0.01,
            "the join at {join} is not silent: {loudest}"
        );
    }
    if let Some(out) = std::env::var_os("HUSHPEN_TEST_WAV_DIR") {
        let out = PathBuf::from(out);
        write_wav(&out.join("paragraph.wav"), &samples);
        let text: Vec<String> = joins.iter().map(ToString::to_string).collect();
        std::fs::write(out.join("paragraph-joins.txt"), text.join("\n")).unwrap();
    }
    worker.finish();
}

fn phonon_worker() -> Worker {
    let dir = model_dir_of(
        "HUSHPEN_TEST_PHONON_DIR",
        phonon::MODEL_ID,
        phonon::WEIGHTS_FILE,
    );
    Worker::start_with(TtsEngine::Phonon, &dir)
}

#[test]
fn phonon_streams_its_audio_at_every_speed() {
    let mut worker = phonon_worker();
    let mut job = 0;
    for voice in [phonon::DEFAULT_VOICE, "maeve"] {
        let mut normal = 0.0;
        for speed in [1.0, 0.5, 1.25, 2.0] {
            job += 1;
            worker.send(&TtsRequest::Speak {
                job,
                text: NUMBERS.into(),
                voice: Some(voice.into()),
                speed,
            });
            let mut samples = Vec::new();
            let mut pieces = 0;
            let stats = loop {
                match worker.next() {
                    TtsEvent::Audio {
                        job: from,
                        sample_rate,
                        samples: piece,
                    } => {
                        assert_eq!((from, sample_rate), (job, phonon::SAMPLE_RATE));
                        samples.extend(piece);
                        pieces += 1;
                    }
                    TtsEvent::Done { job: from, stats } => {
                        assert_eq!(from, job);
                        break stats;
                    }
                    other => panic!("expected audio, got {other:?}"),
                }
            };
            let seconds = samples.len() as f64 / f64::from(phonon::SAMPLE_RATE);
            eprintln!("{voice} at {speed}: {seconds:.1} s in {pieces} pieces, {stats:?}");
            assert!(samples.iter().all(|sample| sample.is_finite()));
            assert!(samples.iter().any(|sample| sample.abs() > 0.05), "silent");
            assert!(
                pieces > 3 && stats.first_audio_ms < stats.ms / 2,
                "{voice} at {speed} came in {pieces} pieces: {stats:?}"
            );
            if speed == 1.0 {
                normal = seconds;
            }
            // The runs of one text differ a little in length, so this leaves some room.
            let length = seconds * f64::from(speed) / normal;
            assert!(
                (0.8..1.25).contains(&length),
                "{voice} at {speed}: {length}"
            );
        }
    }
    let logged = worker.stderr_lines();
    assert!(logged.is_empty(), "the worker logged: {logged:?}");
    worker.finish();
}

#[test]
fn phonon_refuses_a_kokoro_voice_and_stops_on_cancel() {
    let mut worker = phonon_worker();
    worker.speak(1, "Hello.", "af_heart");
    match worker.next() {
        TtsEvent::Error { job, code, .. } => {
            assert_eq!((job, code.as_str()), (Some(1), error::SPEECH_VOICE_MISSING));
        }
        other => panic!("expected the refusal, got {other:?}"),
    }
    worker.speak_with(2, &NUMBERS.repeat(4), None);
    assert!(matches!(worker.next(), TtsEvent::Audio { job: 2, .. }));
    worker.send(&TtsRequest::Cancel { job: 2 });
    let (_, end) = worker.spoken(2);
    assert_eq!(end, TtsEvent::Cancelled { job: 2 });
    worker.speak_with(3, "Hello again.", None);
    let (samples, end) = worker.spoken(3);
    assert!(matches!(end, TtsEvent::Done { .. }), "{end:?}");
    assert!(!samples.is_empty());
    worker.finish();
}
