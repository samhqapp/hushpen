//! A meeting service with fake devices: the tracks are real WAV files, and the engine answers
//! with the words the test gives each side.

use super::*;
use crate::controller::testkit::Rig;
use gpui_kit::{AppContext as _, TestAppContext};
use hushpen_audio::{CaptureEvent, Finished};
use hushpen_core::error::MIC_UNAVAILABLE;
use hushpen_engine::{Failure, Segment, Transcription};
use std::sync::Mutex;
use std::time::Instant;

/// What the fakes do and saw.
#[derive(Default)]
pub struct World {
    /// The processes the recordings asked for.
    pub asked: Vec<Option<u32>>,
    pub refuse: bool,
    /// The computer's sound does not open.
    pub no_computer: bool,
    /// It hangs instead, as in the question of macOS, until a stop or for this long.
    pub hangs: Duration,
    pub length_ms: u64,
    pub you: String,
    pub them: String,
    /// The next answers of the engine fail with this code.
    pub broken: Option<&'static str>,
    /// The files the engine read.
    pub read: Vec<String>,
}

pub type Shared = Arc<Mutex<World>>;

struct FakeTrack {
    path: PathBuf,
    length_ms: u64,
}

impl Track for FakeTrack {
    fn stop(self: Box<Self>) -> Result<Finished, CaptureError> {
        Ok(Finished {
            path: self.path,
            samples: self.length_ms * 16,
            duration_ms: self.length_ms,
        })
    }
}

/// Two seconds of a tone, which the speech finder takes for talk.
fn tone(path: &Path) {
    let samples: Vec<f32> = (0..32_000)
        .map(|n| (n as f32 * 0.09).sin() * if n % 16_000 < 1_600 { 0.0 } else { 0.4 })
        .collect();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    hushpen_audio::write_wav(path, 16_000, &samples).unwrap();
}

pub fn world() -> Shared {
    Arc::new(Mutex::new(World {
        length_ms: 60_000,
        you: "Hi Ana.".to_owned(),
        them: "Hello there.".to_owned(),
        ..World::default()
    }))
}

/// As after a call on a Mac that recorded only silence from the computer.
pub fn sound_not_allowed(cx: &mut TestAppContext, meetings: &Entity<Meetings>) {
    meetings.update(cx, |me, cx| {
        me.say(NOT_ALLOWED);
        cx.notify();
    });
}

pub fn service(cx: &mut TestAppContext, rig: &Rig) -> Entity<Meetings> {
    service_in(cx, rig, &world())
}

pub fn service_in(cx: &mut TestAppContext, rig: &Rig, world: &Shared) -> Entity<Meetings> {
    let (devices, engine) = (Arc::clone(world), Arc::clone(world));
    let record: Recorder = Arc::new(move |wanted: Wanted| {
        let until = Instant::now() + devices.lock().unwrap().hangs;
        while Instant::now() < until && !wanted.stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut world = devices.lock().unwrap();
        world.asked.push(wanted.process);
        if world.refuse {
            return Err(CaptureError {
                code: MIC_UNAVAILABLE,
                detail: "none".to_owned(),
            });
        }
        let track = |path: PathBuf| {
            tone(&path);
            Box::new(FakeTrack {
                path,
                length_ms: world.length_ms,
            }) as Box<dyn Track>
        };
        if !world.them.is_empty() {
            wanted.heard.sink(false)(CaptureEvent::Level(0.5));
        }
        Ok(Tracks {
            you: track(wanted.you),
            them: wanted.them.filter(|_| !world.no_computer).map(track),
        })
    });
    let run: ImportRunner = Arc::new(move |spec: ImportSpec, _, _| {
        let mut world = engine.lock().unwrap();
        let name = spec
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(spec.path.is_file(), "the engine reads a file that is there");
        let text = if name.contains("-you") {
            world.you.clone()
        } else {
            world.them.clone()
        };
        world.read.push(name);
        if let Some(code) = world.broken {
            return JobOutcome::Failed(Failure::new(code, ""));
        }
        JobOutcome::Done(Transcription {
            text: text.clone(),
            language: "en".to_owned(),
            segments: vec![Segment {
                start_ms: 0,
                end_ms: 900,
                text,
            }],
            audio_ms: 2_000,
            decode_ms: 1,
        })
    });
    let (now, work) = (Rc::clone(&rig.now), Rc::clone(&rig.work));
    let parts = Parts {
        storage: Rc::clone(&rig.storage),
        controller: rig.controller.clone(),
        models: rig.models.clone(),
        mic: rig.mic.clone(),
        record,
        run,
        spawn: Rc::new(move |job| {
            work.borrow_mut().push_back(job);
            Ok(())
        }),
        clock: Rc::new(move || now.get()),
    };
    cx.new(|cx| Meetings::new(parts, cx))
}
