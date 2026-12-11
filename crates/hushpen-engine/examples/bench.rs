//! Speed and memory bench behind the site numbers: loads a speech model through the app's own
//! loader (GPU when the app would use it; BENCH_GPU=0 forces CPU; BENCH_THREADS=n sets the
//! thread count, default the app's auto) and transcribes WAV files with
//! the app's default options. Prints one JSON line per load and per run; the load is not timed
//! into a run. On macOS each run line also carries the process phys_footprint and its peak.
//! usage: bench <model> <detector> <runs> <wav>...
//! BENCH_EAGER=1 plays each WAV in real time into live dictation, as the microphone would, and
//! times Stop (the last sample) to text; a plain run's secs is that time for a batch decode.
//! The site's bench clips and the 5, 10 and 30 minute files hold private speech: keep them and
//! the output outside the repository.

use hushpen_core::threads::auto_threads;
use hushpen_engine::{CancelFlag, LoadOptions, TranscribeOptions};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The WAV as the microphone gives it: 100 ms at a time, no faster than real time.
struct RealTime<'a> {
    pcm: &'a [f32],
    at: usize,
    started: Instant,
    stopped: Option<Instant>,
}

impl hushpen_engine::PcmSource for RealTime<'_> {
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, hushpen_engine::EngineError> {
        let end = (self.at + 1600).min(self.pcm.len());
        let due = self.started + Duration::from_secs_f64(end as f64 / 16_000.0);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        out.extend_from_slice(&self.pcm[self.at..end]);
        self.at = end;
        let more = end < self.pcm.len();
        if !more {
            // The talk ends when its last sample is due, even when a slow model reads it later:
            // the user waits from then.
            self.stopped.get_or_insert(due);
        }
        Ok(more)
    }

    fn fraction_read(&self) -> f32 {
        0.0
    }
}

fn read_wav(path: &str) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).expect("wav");
    let spec = reader.spec();
    assert_eq!(spec.sample_rate, 16_000, "{path}: need 16 kHz");
    assert_eq!(spec.channels, 1, "{path}: need mono");
    reader
        .samples::<i16>()
        .map(|s| f32::from(s.expect("sample")) / 32768.0)
        .collect()
}

/// macOS phys_footprint and its peak in MB (the Activity Monitor Memory column); 0 elsewhere.
fn footprint_mb() -> (u64, u64) {
    let Ok(out) = Command::new("footprint")
        .args([
            "-p",
            &std::process::id().to_string(),
            "-f",
            "bytes",
            "--noCategories",
        ])
        .output()
    else {
        return (0, 0);
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(name))
            .and_then(|rest| rest.trim().trim_end_matches(" B").parse::<u64>().ok())
            .map_or(0, |bytes| bytes / 1_000_000)
    };
    (field("phys_footprint:"), field("phys_footprint_peak:"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (model, detector, runs) = (&args[0], &args[1], args[2].parse::<usize>().unwrap());
    let config = hushpen_engine::server_config_with_detector(detector.into());
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    let gpu = std::env::var("BENCH_GPU").map_or(hushpen_engine::gpu_available(), |v| v != "0");
    let options = LoadOptions {
        gpu,
        threads: std::env::var("BENCH_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| auto_threads(cpus)),
    };
    let start = Instant::now();
    let mut engine = (config.loader)(Path::new(model), options).expect("load");
    let (mb, peak) = footprint_mb();
    println!(
        "{{\"load_s\":{:.3},\"gpu\":{},\"threads\":{},\"footprint_mb\":{mb},\"peak_mb\":{peak}}}",
        start.elapsed().as_secs_f64(),
        engine.gpu_in_use(),
        options.threads
    );
    // BENCH_LANG=de passes the spoken language, as the app's language setting does.
    let transcribe = TranscribeOptions {
        language: std::env::var("BENCH_LANG").ok(),
        ..TranscribeOptions::default()
    };
    for wav in &args[3..] {
        let pcm = read_wav(wav);
        for run in 0..runs {
            // The process peak also holds the load; a sampler finds the most taken during the job.
            let (done, job_max) = (
                Arc::new(AtomicBool::new(false)),
                Arc::new(AtomicU64::new(0)),
            );
            let sampler = {
                let (done, job_max) = (done.clone(), job_max.clone());
                std::thread::spawn(move || {
                    while !done.load(Ordering::Relaxed) {
                        job_max.fetch_max(footprint_mb().0, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                })
            };
            let start = Instant::now();
            let (out, secs) = if std::env::var_os("BENCH_EAGER").is_some() {
                let mut source = RealTime {
                    pcm: &pcm,
                    at: 0,
                    started: start,
                    stopped: None,
                };
                let out = engine
                    .transcribe_live(&mut source, &transcribe, &CancelFlag::new(), &mut |_| {})
                    .expect("transcribe");
                (out, source.stopped.unwrap_or(start).elapsed().as_secs_f64())
            } else {
                let out = engine
                    .transcribe(&pcm, &transcribe, &CancelFlag::new())
                    .expect("transcribe");
                (out, start.elapsed().as_secs_f64())
            };
            done.store(true, Ordering::Relaxed);
            sampler.join().unwrap();
            let (mb, peak) = footprint_mb();
            let job = job_max.load(Ordering::Relaxed).max(mb);
            println!(
                "{{\"wav\":{},\"run\":{run},\"audio_s\":{:.3},\"secs\":{secs:.3},\"footprint_mb\":{mb},\"job_peak_mb\":{job},\"peak_mb\":{peak},\"text\":{}}}",
                serde_json::Value::String(wav.clone()),
                pcm.len() as f64 / 16_000.0,
                serde_json::Value::String(out.text)
            );
        }
    }
}
