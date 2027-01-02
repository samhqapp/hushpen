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

fn gpu_manager() -> Manager {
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
    manager
}

#[test]
fn late_gpu_pick_keeps_cpu_models_until_a_gpu_load() {
    let mut manager = gpu_manager();
    manager.running = Some(worker(Start::Early));
    manager.gpu = false;
    let mut next = LoadSpec {
        path: "en-ru-uk.tzf.gz".into(),
        gpu: true,
        threads: 2,
        idle: hushpen_core::idle::Idle::KEEP,
        keep: true,
    };
    manager.current = Some(next.clone());
    assert!(!manager.should_move_to_gpu(None));
    assert!(!manager.should_move_to_gpu(Some(&next)));
    next.path = "ggml-base-q5_1.bin".into();
    next.gpu = false;
    assert!(!manager.should_move_to_gpu(Some(&next)));
    next.gpu = true;
    assert!(manager.should_move_to_gpu(Some(&next)));
    manager.current = Some(next);
    assert!(manager.should_move_to_gpu(None));
    manager.running = Some(worker(Start::Picked));
    assert!(!manager.should_move_to_gpu(None));
    manager.running = Some(worker(Start::Fixed));
    assert!(!manager.should_move_to_gpu(None));
}

#[test]
fn gpu_deadline_retries_even_with_pongs() {
    use std::time::Duration;
    let recording = tempfile::NamedTempFile::new().unwrap();
    recording.as_file().set_len(240 * 32_000).unwrap();
    for loading in [false, true] {
        let mut manager = gpu_manager();
        let (loaded, result) = mpsc::channel();
        if loading {
            manager.gpu = false;
            manager.command(Cmd::Load {
                auto_language: false,
                spec: LoadSpec {
                    path: "model".into(),
                    gpu: true,
                    threads: 2,
                    idle: hushpen_core::idle::Idle::KEEP,
                    keep: true,
                },
                reply: loaded,
            });
        }
        let (reply, outcome) = mpsc::channel();
        manager.send_job(
            1,
            Work::Live {
                spec: TranscribeSpec {
                    wav_path: recording.path().into(),
                    language: None,
                    prompt: None,
                },
                partial: Arc::new(|_| {}),
                finished: false,
            },
            None,
            reply,
        );
        let later = Instant::now() + Duration::from_secs(600);
        manager.running.as_mut().unwrap().last_pong = later;
        if !loading {
            manager.watch_child(later);
            assert!(manager.running.is_some());
            manager.command(Cmd::FinishLive { job: 1 });
            manager.watch_child(Instant::now() + Duration::from_secs(530));
            assert!(manager.running.is_some());
        } else {
            manager.watch_child(Instant::now() + Duration::from_secs(110));
            assert!(manager.running.is_some());
        }
        manager.watch_child(later);
        assert!(manager.cpu_only);
        assert_eq!(manager.pending.len(), 1);
        assert!(matches!(outcome.try_recv(), Err(mpsc::TryRecvError::Empty)));
        if loading {
            assert_eq!(manager.unsent_loads.len(), 1);
            assert!(matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)));
            manager.command(Cmd::FinishLive { job: 1 });
        }
        let mut cpu = worker(Start::Fixed);
        cpu.ready = false;
        manager.running = Some(cpu);
        manager.event(Event::Ready {
            version: "test".into(),
            protocol: hushpen_core::protocol::PROTOCOL_VERSION,
            gpu: false,
            remote_live: false,
        });
        assert!(manager.pending.is_empty());
        assert!(
            matches!(&manager.inflight[&1].work, Work::Live { finished: true, spec, .. }
            if spec.wav_path == recording.path())
        );
        assert_eq!(manager.sent_loads.len(), usize::from(loading));
        manager.down("CPU failed", Restart::Backoff);
        assert!(manager.pending.is_empty());
        assert!(matches!(outcome.try_recv(), Ok(JobOutcome::Failed(_))));
    }
}

#[test]
fn a_gpu_failure_replays_the_same_finished_recording_once_on_cpu() {
    let mut manager = gpu_manager();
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
