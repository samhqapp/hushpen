//! A real WASAPI loopback session with no microphone stream.
#![cfg(target_os = "windows")]

use cpal::traits::HostTrait;
use hushpen_audio::system_sound::Scope;
use hushpen_audio::{Capture, CaptureEvent, EventSink};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[test]
fn a_missing_microphone_does_not_block_loopback_or_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.wav");
    let (events, received) = mpsc::channel();
    let mic_sink: EventSink = Arc::new(move |event| {
        let _ = events.send(event);
    });
    // Exercise the real default on machines without inputs. Never open a
    // working microphone on a developer's machine.
    let host = cpal::default_host();
    let missing = if host.default_input_device().is_none() {
        "default"
    } else {
        "missing-device"
    };
    let mic = Capture::start(missing, dir.path().join("mic.wav"), mic_sink).unwrap();
    assert!(matches!(
        received.recv_timeout(Duration::from_secs(5)),
        Ok(CaptureEvent::StartFailed(_))
    ));

    let cancel = AtomicBool::new(false);
    let sink: EventSink = Arc::new(|_| {});
    let target = std::process::id();
    let result = Capture::start_system(Some(target), path.clone(), sink, &cancel);
    if result.is_err() && host.default_output_device().is_none() {
        // Older Windows builds without process capture require an output.
        assert!(!path.exists());
        mic.stop().unwrap();
        return;
    }
    let (sound, scope) = result.unwrap();
    assert!(scope == Scope::Program(target) || scope == Scope::Computer);
    std::thread::sleep(Duration::from_millis(300));

    let (done, answer) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        mic.stop().unwrap();
        done.send(sound.stop().unwrap()).unwrap();
    });
    let finished = answer
        .recv_timeout(Duration::from_secs(5))
        .expect("loopback stop hung");
    worker.join().unwrap();
    let wav = hound::WavReader::open(path).unwrap();
    assert_eq!(u64::from(wav.duration()), finished.samples);
    assert!(finished.duration_ms >= 250, "the silent interval was lost");
}
