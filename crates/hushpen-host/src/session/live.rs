use super::{Output, Workers, finish_speech, invalid, lock, send};
use hound::{SampleFormat, WavSpec, WavWriter};
use hushpen_core::dictation::{PAIRED_CAPTURE_TIMEOUT, PAIRED_WAV_BYTES};
use hushpen_core::protocol::Event;
use hushpen_engine::{JobOutcome, PartialSink, TranscribeSpec};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(super) struct Input {
    pub job: u64,
    worker_job: u64,
    writer: WavWriter<BufWriter<File>>,
    bytes: u64,
    until: Instant,
    /// When the client's last audio arrived, so the log can split host time from transport.
    finished: Arc<OnceLock<Instant>>,
}

fn partial_sink(
    latest: Arc<Mutex<Option<String>>>,
) -> (PartialSink, std::sync::mpsc::Receiver<()>) {
    let (wake, updates) = std::sync::mpsc::sync_channel(1);
    let sink = Arc::new(move |text| {
        *lock(&latest) = Some(text);
        let _ = wake.try_send(());
    });
    (sink, updates)
}

impl Input {
    pub fn start(
        request: &Value,
        cache: &Path,
        workers: &Arc<Workers>,
        output: &Output,
        jobs: &Arc<Mutex<HashMap<u64, u64>>>,
    ) -> io::Result<Self> {
        let fields = request
            .as_object()
            .ok_or_else(|| invalid("invalid live audio request"))?;
        if fields
            .keys()
            .any(|key| !matches!(key.as_str(), "type" | "job" | "language" | "prompt"))
        {
            return Err(invalid("unknown live audio field"));
        }
        let job = request["job"]
            .as_u64()
            .ok_or_else(|| invalid("invalid live job id"))?;
        let language = match &request["language"] {
            Value::Null => None,
            Value::String(code) if code.len() <= 16 => Some(code.clone()),
            _ => return Err(invalid("invalid live audio language")),
        };
        let prompt = match &request["prompt"] {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            _ => return Err(invalid("invalid live audio prompt")),
        };
        let audio = tempfile::Builder::new().suffix(".wav").tempfile_in(cache)?;
        let format = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer =
            WavWriter::new(BufWriter::new(audio.reopen()?), format).map_err(io::Error::other)?;
        writer.flush().map_err(io::Error::other)?;
        if !workers.claim(hushpen_core::remote::manage::Part::Speech) {
            return Err(invalid("speech worker is busy"));
        }
        let activity = workers.job_started();
        let latest = Arc::new(Mutex::new(None));
        let (partial, updates) = partial_sink(Arc::clone(&latest));
        let handle = workers.speech.transcribe_live(
            TranscribeSpec {
                wav_path: audio.path().into(),
                language,
                prompt,
            },
            partial,
        );
        let worker_job = handle.id();
        lock(jobs).insert(job, worker_job);
        let workers = Arc::clone(workers);
        let output = Arc::clone(output);
        let jobs = Arc::clone(jobs);
        let until = Instant::now() + PAIRED_CAPTURE_TIMEOUT;
        let finished = Arc::new(OnceLock::<Instant>::new());
        let tail = Arc::clone(&finished);
        std::thread::spawn(move || {
            let _activity = activity;
            let deadline = until + Duration::from_secs(300);
            // The supervisor drops the partial sink when it settles the job.
            let outcome = loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    handle.cancel();
                    break JobOutcome::Cancelled;
                }
                if updates.recv_timeout(left).is_err() {
                    break handle
                        .wait_timeout(deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(|| {
                            handle.cancel();
                            JobOutcome::Cancelled
                        });
                }
                let text = lock(&latest).take();
                if let Some(text) = text
                    && send(&output, &Event::Partial { job, text }.to_json()).is_err()
                {
                    handle.cancel();
                    break JobOutcome::Cancelled;
                }
            };
            finish_speech(outcome, job, &output);
            if let Some(at) = tail.get() {
                log::info!("LIVE_TAIL job={job} ms={}", at.elapsed().as_millis());
            }
            drop(audio);
            lock(&jobs).remove(&job);
            workers.release(hushpen_core::remote::manage::Part::Speech);
        });
        Ok(Self {
            job,
            worker_job,
            writer,
            bytes: 0,
            until,
            finished,
        })
    }

    pub fn deadline(&self) -> Instant {
        self.until.min(Instant::now() + Duration::from_secs(60))
    }

    pub fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes += bytes.len() as u64;
        if Instant::now() >= self.until || self.bytes > PAIRED_WAV_BYTES {
            return Err(invalid("live audio exceeded its transfer limit"));
        }
        if bytes.is_empty() || bytes.len() > 64 * 1024 || !bytes.len().is_multiple_of(2) {
            return Err(invalid("invalid live PCM frame"));
        }
        for pair in bytes.as_chunks::<2>().0 {
            self.writer
                .write_sample(i16::from_le_bytes(*pair))
                .map_err(io::Error::other)?;
        }
        self.writer.flush().map_err(io::Error::other)
    }

    pub fn finish(self, workers: &Workers) -> io::Result<()> {
        let _ = self.finished.set(Instant::now());
        self.writer.finalize().map_err(io::Error::other)?;
        workers.speech.finish_live(self.worker_job);
        Ok(())
    }
}

#[test]
fn partials_wake_immediately_and_completion_disconnects() {
    let latest = Arc::new(Mutex::new(None));
    let (send, updates) = partial_sink(latest.clone());
    send("one".into());
    send("one two".into());
    assert_eq!(updates.try_recv(), Ok(()));
    assert_eq!(lock(&latest).take().as_deref(), Some("one two"));
    drop(send);
    assert_eq!(
        updates.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
}
