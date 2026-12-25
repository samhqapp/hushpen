//! A call on a real PipeWire server: the user's side and the other side in two files. The test
//! needs, started by someone else: an output, a microphone that hears a 440 Hz tone, a program
//! `zoom` that records it and plays 1500 Hz, and another program that plays 3000 Hz.
#![cfg(target_os = "linux")]

use hushpen_audio::system_sound::Scope;
use hushpen_audio::{Capture, EventSink};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The strength of one tone in a track, 1.0 for a full-scale sine.
fn tone(path: &Path, hz: f64) -> f64 {
    let mut track = hound::WavReader::open(path).unwrap();
    // The first second has the start of the streams.
    let samples: Vec<f64> = track
        .samples::<i16>()
        .skip(16_000)
        .map(|sample| f64::from(sample.unwrap()) / 32_768.0)
        .collect();
    assert!(samples.len() > 16_000, "{} is short", path.display());
    let step = std::f64::consts::TAU * hz / 16_000.0;
    let (mut sin, mut cos) = (0.0, 0.0);
    for (n, sample) in samples.iter().enumerate() {
        sin += sample * (step * n as f64).sin();
        cos += sample * (step * n as f64).cos();
    }
    2.0 * f64::hypot(sin, cos) / samples.len() as f64
}

fn process(name: &str) -> u32 {
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .find(|id: &u32| {
            std::fs::read_to_string(format!("/proc/{id}/comm"))
                .is_ok_and(|comm| comm.trim() == name)
        })
        .unwrap_or_else(|| panic!("no program {name}"))
}

#[test]
#[ignore = "needs a real PipeWire server with the programs of the module comment"]
fn a_call_is_recorded_on_two_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let (you, them, all) = (
        dir.path().join("you.wav"),
        dir.path().join("them.wav"),
        dir.path().join("all.wav"),
    );
    let sink: EventSink = Arc::new(|_| {});
    let zoom = process("zoom");
    let mic = Capture::start("default", you.clone(), Arc::clone(&sink)).unwrap();
    let (call, scope) = Capture::start_system(Some(zoom), them.clone(), Arc::clone(&sink)).unwrap();
    assert_eq!(scope, Scope::Program(zoom));
    let (computer, scope) = Capture::start_system(None, all.clone(), sink).unwrap();
    assert_eq!(scope, Scope::Computer);
    std::thread::sleep(Duration::from_secs(5));
    for capture in [mic, call, computer] {
        let done = capture.stop().unwrap();
        assert!(done.duration_ms >= 4_500, "{} ms", done.duration_ms);
    }
    for (name, path) in [("you", &you), ("them", &them), ("all", &all)] {
        let heard = [440.0, 1_500.0, 3_000.0].map(|hz| tone(path, hz));
        println!("{name}: 440, 1500, 3000 Hz at {heard:.3?}");
    }
    let has = |path: &Path, hz| tone(path, hz) > 0.1;
    let lacks = |path: &Path, hz| tone(path, hz) < 0.01;
    assert!(has(&you, 440.0) && lacks(&you, 1_500.0) && lacks(&you, 3_000.0));
    assert!(has(&them, 1_500.0) && lacks(&them, 440.0) && lacks(&them, 3_000.0));
    assert!(has(&all, 1_500.0) && has(&all, 3_000.0) && lacks(&all, 440.0));
}

#[test]
#[ignore = "needs a computer without a PipeWire server"]
fn without_pipewire_the_computer_sound_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("them.wav");
    let started = std::time::Instant::now();
    let refused = Capture::start_system(None, path.clone(), Arc::new(|_| {}));
    assert!(refused.is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!path.exists(), "no empty file stays");
}
