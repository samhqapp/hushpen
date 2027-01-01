use super::*;
use crate::client::{ChildSpec, TranscribeSpec};
use crate::gpu_pick::Start;
use std::sync::mpsc;

fn worker(start: Start) -> Running {
    let now = Instant::now();
    Running {
        child: None,
        stdin: Box::new(std::io::sink()),
        spawned: now,
        start,
        ready: true,
        last_pong: now,
        next_ping: now,
    }
}

#[test]
fn a_gpu_failure_replays_the_same_finished_recording_once_on_cpu() {
    let (sender, receiver) = mpsc::channel();
    let mut manager = Manager::new(Setup {
        parked: false,
        spec: crate::Link::Child(ChildSpec {
            program: "unused".into(),
            args: vec![],
        }),
        timing: Timing::default(),
        log: EngineLog::discard(),
        shared: Arc::new(Shared::new()),
        sender,
        receiver,
    });
    manager.running = Some(worker(Start::Picked));
    manager.gpu = true;
    let spec = TranscribeSpec {
        wav_path: "recording.wav".into(),
        language: Some("en".into()),
        prompt: None,
    };
    let (reply, result) = mpsc::channel();
    let (cancel, cancelled) = mpsc::channel();
    manager.send_job(1, Work::Wav(spec.clone()), None, cancel);
    manager.command(Cmd::Cancel { job: 1 });
    manager.send_job(
        2,
        Work::Live {
            spec: spec.clone(),
            partial: Arc::new(|_| {}),
            finished: false,
        },
        None,
        reply,
    );
    manager.command(Cmd::FinishLive { job: 2 });
    manager.event(Event::error(
        Some(2),
        hushpen_core::error::ENGINE_CRASHED,
        "driver",
    ));
    assert!(manager.cpu_only);
    assert_eq!(cancelled.try_recv(), Ok(JobOutcome::Cancelled));
    assert_eq!(manager.pending.len(), 1);
    let retry = manager.pending.pop_front().unwrap();
    assert_eq!(retry.job, 2);
    assert!(
        matches!(&retry.work, Work::Live { spec: original, finished: true, .. } if *original == spec)
    );
    manager.running = Some(worker(Start::Fixed));
    manager.send_job(retry.job, retry.work, retry.progress, retry.reply);
    manager.down("CPU failed", Restart::Backoff);
    assert!(manager.pending.is_empty());
    assert!(matches!(result.try_recv(), Ok(JobOutcome::Failed(_))));
}
