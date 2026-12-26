//! A call on a real PipeWire server: the user's side and the other side in two files. The test
//! needs, started by someone else: an output, a microphone that hears a 440 Hz tone, a program
//! `zoom` that records it and plays 1500 Hz, and a program `music` that plays 3000 Hz.
#![cfg(target_os = "linux")]

use hushpen_audio::system_sound::Scope;
use hushpen_audio::{Capture, CaptureError, EventSink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn computer_sound(
    program: Option<u32>,
    path: PathBuf,
    sink: EventSink,
) -> Result<(Capture, Scope), CaptureError> {
    Capture::start_system(program, path, sink, &AtomicBool::new(false))
}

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

/// The first process of this name, which started its others.
fn process(name: &str) -> u32 {
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|id: &u32| {
            std::fs::read_to_string(format!("/proc/{id}/comm"))
                .is_ok_and(|comm| comm.trim() == name)
        })
        .min()
        .unwrap_or_else(|| panic!("no program {name}"))
}

/// The other side alone, without a microphone and without `pw-dump`: on a PulseAudio server, or
/// on a PipeWire that has only its PulseAudio server. `zoom` plays 1500 Hz from a process the
/// first `zoom` started, and `music` plays 3000 Hz.
#[test]
#[ignore = "needs a real sound server with the programs zoom and music"]
fn the_other_side_is_recorded_alone_without_pw_dump() {
    let dir = tempfile::tempdir().unwrap();
    let (them, all) = (dir.path().join("them.wav"), dir.path().join("all.wav"));
    let sink: EventSink = Arc::new(|_| {});
    let zoom = process("zoom");
    let (call, scope) = computer_sound(Some(zoom), them.clone(), Arc::clone(&sink)).unwrap();
    assert_eq!(scope, Scope::Program(zoom));
    let (computer, scope) = computer_sound(None, all.clone(), sink).unwrap();
    assert_eq!(scope, Scope::Computer);
    std::thread::sleep(Duration::from_secs(5));
    for capture in [call, computer] {
        let done = capture.stop().unwrap();
        assert!(done.duration_ms >= 4_500, "{} ms", done.duration_ms);
    }
    for (name, path) in [("them", &them), ("all", &all)] {
        let heard = [1_500.0, 3_000.0].map(|hz| tone(path, hz));
        println!("{name}: 1500, 3000 Hz at {heard:.3?}");
    }
    assert!(tone(&them, 1_500.0) > 0.1 && tone(&them, 3_000.0) < 0.01);
    assert!(tone(&all, 1_500.0) > 0.1 && tone(&all, 3_000.0) > 0.1);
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
    let (call, scope) = computer_sound(Some(zoom), them.clone(), Arc::clone(&sink)).unwrap();
    assert_eq!(scope, Scope::Program(zoom));
    let (computer, scope) = computer_sound(None, all.clone(), sink).unwrap();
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

fn run(program: &str, args: &[&str]) {
    let status = std::process::Command::new(program).args(args).status();
    assert!(status.unwrap().success(), "{program} {args:?}");
}

/// The output changes twice in a call, and the sound server hangs at its end.
#[test]
#[ignore = "needs a real PipeWire server with the programs of the module comment"]
fn a_change_of_output_is_followed_and_a_hung_server_does_not_hold_the_stop() {
    let dir = tempfile::tempdir().unwrap();
    let (them, all) = (dir.path().join("them.wav"), dir.path().join("all.wav"));
    let sink: EventSink = Arc::new(|_| {});
    let zoom = process("zoom");
    let dump = std::process::Command::new("pw-dump").output().unwrap();
    let graph = hushpen_core::meeting::pipewire::read(&dump.stdout).unwrap();
    let speaker = graph.default_sink.clone().unwrap();
    let number = |pid: u32| graph.voice(|id| id == pid).unwrap().serial.to_string();
    let (voice, other) = (number(zoom), number(process("music")));
    run(
        "pactl",
        &["load-module", "module-null-sink", "sink_name=headset"],
    );

    let (call, _) = computer_sound(Some(zoom), them.clone(), Arc::clone(&sink)).unwrap();
    let (computer, _) = computer_sound(None, all.clone(), sink).unwrap();
    let wait = || std::thread::sleep(Duration::from_secs(5));
    wait();
    // The call moves to the headset, and the other player, which would follow, stays behind.
    run("pactl", &["set-default-sink", "headset"]);
    run("pactl", &["move-sink-input", &voice, "headset"]);
    run("pactl", &["move-sink-input", &other, &speaker]);
    wait();
    run("pactl", &["set-default-sink", &speaker]);
    run("pactl", &["move-sink-input", &voice, &speaker]);
    wait();
    let server = process("pipewire-pulse").to_string();
    run("kill", &["-STOP", &server]);
    std::thread::sleep(Duration::from_millis(1_500));
    let asked = std::time::Instant::now();
    let done = [call, computer].map(|capture| capture.stop().unwrap());
    let took = asked.elapsed();
    run("kill", &["-CONT", &server]);
    assert!(took < Duration::from_secs(8), "{took:?}");
    assert!(done.iter().all(|done| done.duration_ms >= 16_000));

    // Each piece leaves out the time around a change.
    let piece = |path: &Path, from: usize| {
        let mut track = hound::WavReader::open(path).unwrap();
        let samples: Vec<i16> = track
            .samples::<i16>()
            .skip(from * 16_000)
            .take(3 * 16_000)
            .map(Result::unwrap)
            .collect();
        let cut = dir.path().join("cut.wav");
        let mut file = hound::WavWriter::create(&cut, track.spec()).unwrap();
        samples
            .iter()
            .for_each(|sample| file.write_sample(*sample).unwrap());
        file.finalize().unwrap();
        [1_500.0, 3_000.0].map(|hz| tone(&cut, hz) > 0.1)
    };
    let heard = |path: &Path| [1, 7, 12].map(|from| piece(path, from));
    println!("stopped in {took:?}");
    assert_eq!(heard(&them), [[true, false]; 3], "only the call");
    assert_eq!(heard(&all), [[true, true], [true, false], [true, true]]);
}

#[test]
#[ignore = "needs a computer without a PipeWire server"]
fn without_pipewire_the_computer_sound_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("them.wav");
    let started = std::time::Instant::now();
    let refused = computer_sound(None, path.clone(), Arc::new(|_| {}));
    assert!(refused.is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!path.exists(), "no empty file stays");
}
