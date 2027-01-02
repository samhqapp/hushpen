//! Shared fixtures for the controller and Home tests: a fake microphone, a fake engine that
//! answers from a queue, a models folder on disk, and a clock the test moves by hand.

use super::{CancelToken, Clock, Controller, Engine, InsertSupport};
use crate::dictation::Dictation;
use crate::engine_host::LoadProblem;
use crate::mic::{Mic, MicBackend, MicSession};
use crate::models::{Models, Spawner};
use crate::net::download::{Outcome, Progress, Spec};
use crate::storage;
use gpui_kit::{AppContext, ClipboardItem, Entity, TestAppContext};
use hushpen_audio::{CaptureError, EventSink, FeedInfo, Finished, InputDevice};
use hushpen_core::catalog::Catalog;
use hushpen_core::dictation::{AppEvent, State};
use hushpen_core::insert::flow::Step;
use hushpen_core::insert::{Chord, Outcome as InsertOutcome, Overrides, Report, Restore};
use hushpen_core::shortcut::BUILT_IN_HANDS_FREE;
use hushpen_engine::{JobOutcome, TranscribeSpec, Transcription};
use hushpen_platform::insert::{FieldWatch, Inserter, Target, UndoError};
use hushpen_store::data_dir::DataDir;
use hushpen_store::model_files;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub type Work = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

pub struct FakeMic {
    pub start_error: Mutex<Option<CaptureError>>,
    pub starts: std::sync::atomic::AtomicUsize,
    /// How many sessions let the microphone go.
    pub stops: Arc<std::sync::atomic::AtomicUsize>,
    /// The sink of the newest session, so a test can send levels.
    pub sink: Mutex<Option<EventSink>>,
}

struct FakeSession {
    path: PathBuf,
    stops: Arc<std::sync::atomic::AtomicUsize>,
}

impl MicBackend for FakeMic {
    fn list(&self) -> Result<Vec<InputDevice>, CaptureError> {
        Ok(Vec::new())
    }

    fn start(
        &self,
        _device: &str,
        path: PathBuf,
        sink: EventSink,
    ) -> Result<Box<dyn MicSession>, CaptureError> {
        self.starts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *self.sink.lock().unwrap() = Some(sink);
        if let Some(error) = self.start_error.lock().unwrap().clone() {
            return Err(error);
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"wav").unwrap();
        let stops = Arc::clone(&self.stops);
        Ok(Box::new(FakeSession { path, stops }))
    }
}

impl MicSession for FakeSession {
    fn stop(self: Box<Self>) -> Result<Finished, CaptureError> {
        self.stops.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Finished {
            path: self.path,
            samples: 16_000,
            duration_ms: 1000,
        })
    }

    fn feed_wav(&self, _path: &Path) -> Result<FeedInfo, CaptureError> {
        Ok(FeedInfo {
            duration_ms: 1000,
            sample_rate: 16_000,
            channels: 1,
        })
    }
}

pub const BASE: &[u8] = b"base model bytes";
pub const TINY_EN: &[u8] = b"tiny english model";
// Speech rows sort by size after the default, so these grow in catalog order.
const PARAKEET: &[u8] = b"parakeet model bytes";
const TURBO: &[u8] = b"turbo model bytes here";
const SMALL: &[u8] = b"small model bytes, the end";

/// The ids of the shipped models that the option tests choose. Like `base` and `tiny.en`, their
/// files are fake bodies that nothing loads.
pub const PARAKEET_ID: &str = hushpen_core::catalog::SPEECH_DEFAULT;
pub const TURBO_ID: &str = hushpen_core::catalog::SPEECH_TURBO;
pub const SMALL_ID: &str = "small-q5_1";

fn body_of(id: &str) -> &'static [u8] {
    match id {
        "base" => BASE,
        PARAKEET_ID => PARAKEET,
        TURBO_ID => TURBO,
        SMALL_ID => SMALL,
        _ => TINY_EN,
    }
}

fn catalog() -> &'static Catalog {
    let entry = |id: &str, body: &[u8], languages: &str, default: bool| {
        json!({
            "id": id,
            "name": id,
            "file": format!("ggml-{id}.bin"),
            "bytes": body.len(),
            "sha256": model_files::hex(&Sha256::digest(body)),
            "url": format!("https://huggingface.co/test/{id}.bin"),
            "license": "MIT",
            "languages": languages,
            "default": default,
        })
    };
    let text = json!({"whisper": [
        entry("base", BASE, "multilingual", true),
        entry("tiny.en", TINY_EN, "english", false),
        entry(PARAKEET_ID, PARAKEET, "european", false),
        entry(TURBO_ID, TURBO, "multilingual", false),
        entry(SMALL_ID, SMALL, "multilingual", false),
    ]})
    .to_string();
    Box::leak(Box::new(Catalog::parse(&text).unwrap()))
}

pub fn outcome_text(text: &str, language: &str) -> JobOutcome {
    JobOutcome::Done(Transcription {
        text: text.into(),
        language: language.into(),
        segments: Vec::new(),
        audio_ms: 1000,
        decode_ms: 10,
    })
}

pub struct Rig {
    pub controller: Entity<Controller>,
    pub dictation: Entity<Dictation>,
    pub mic: Entity<Mic>,
    pub models: Entity<Models>,
    pub storage: Rc<storage::Storage>,
    pub work: Work,
    pub outcomes: Arc<Mutex<VecDeque<JobOutcome>>>,
    pub specs: Arc<Mutex<Vec<TranscribeSpec>>>,
    /// The cancel token of each job the fake engine was given, oldest first.
    pub tokens: Arc<Mutex<Vec<Arc<CancelToken>>>>,
    pub problem: Rc<RefCell<Option<LoadProblem>>>,
    pub mic_backend: Arc<FakeMic>,
    /// The controller's clock, in milliseconds.
    pub now: Rc<Cell<u64>>,
    _tmp: tempfile::TempDir,
}

/// Settings on the rig's store and microphone, opened on `page` in `shell`: the Microphone row
/// lives on Microphone & sounds, Record and the language on Dictation.
pub fn open_settings(
    cx: &mut TestAppContext,
    rig: &Rig,
    shell: &Entity<crate::shell::Shell>,
    page: crate::settings::SettingsPage,
) {
    let settings = cx.new(|cx| {
        crate::settings::Settings::new(
            crate::settings::Parts {
                storage: Rc::clone(&rig.storage),
                mic: rig.mic.clone(),
                login: None,
                default_data_dir: Some(rig.storage.data.root().to_path_buf()),
                restart: Some(Rc::new(|_, _, _, _| Ok(()))),
            },
            cx,
        )
    });
    shell.update(cx, |shell, cx| {
        shell.attach_settings(settings, cx);
        shell.open_settings(page, cx);
    });
}

/// Clicks `id` the way a person does: scrolls the page from its top until the control shows.
pub fn click_scrolled(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    id: impl Into<gpui_kit::SharedString>,
) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{ScrollDelta, point, px};
    let id = id.into();
    let scroll = |cx: &mut TestAppContext, by: f32| {
        cx.update_window(handle, |_, window, cx| {
            window.scroll(
                "content.scroll",
                ScrollDelta::Pixels(point(px(0.0), px(by))),
                cx,
            );
            window.render_frame(cx);
        })
        .unwrap()
    };
    scroll(cx, 10_000.0);
    for _ in 0..60 {
        let shown = cx
            .update_window(handle, |_, window, _| {
                window.try_find(id.clone()).is_some_and(|found| {
                    found.visible() && found.bounds().bottom() <= window.viewport_size().height
                })
            })
            .unwrap();
        if shown {
            break;
        }
        scroll(cx, -80.0);
    }
    cx.update_window(handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

/// `files` are the models on disk (`base`, `tiny.en`, `PARAKEET_ID`, `TURBO_ID`, `SMALL_ID`);
/// `chosen` is `dictation.modelId`.
pub fn rig(cx: &mut TestAppContext, files: &[&str], chosen: &str) -> Rig {
    let tmp = tempfile::tempdir().unwrap();
    let storage = Rc::new(storage::open(DataDir::open(tmp.path().join("data")).unwrap()).unwrap());
    std::fs::create_dir_all(storage.data.whisper_models_dir()).unwrap();
    for id in files {
        let body = body_of(id);
        let path = storage
            .data
            .whisper_models_dir()
            .join(format!("ggml-{id}.bin"));
        std::fs::write(&path, body).unwrap();
        model_files::write_stamp(&path, &model_files::hex(&Sha256::digest(body))).unwrap();
    }
    storage
        .settings
        .set("dictation.modelId", json!(chosen))
        .unwrap();
    // The pipeline tests compare the engine's words with the inserted words; the cleanup tests
    // turn the rules on.
    storage.settings.set("cleanup.rules", json!(false)).unwrap();
    // The store seeds the defaults of the system the test runs on. The double-tap tests need
    // the built-in hands-free gestures, which only Linux has by default.
    storage
        .settings
        .set("shortcut.handsFree", json!(BUILT_IN_HANDS_FREE))
        .unwrap();
    let work: Work = Rc::default();
    let queue = Rc::clone(&work);
    let spawn: Spawner = Rc::new(move |job| {
        queue.borrow_mut().push_back(job);
        Ok(())
    });
    let mic_backend = Arc::new(FakeMic {
        start_error: Mutex::new(None),
        starts: std::sync::atomic::AtomicUsize::new(0),
        stops: Arc::default(),
        sink: Mutex::default(),
    });
    let mic = cx.new(|cx| Mic::new(Rc::clone(&storage), mic_backend.clone(), cx));
    let models = cx.new(|cx| {
        Models::new(
            Rc::clone(&storage),
            catalog(),
            crate::models::Machine::test(),
            Arc::new(
                |_: &Spec, _: &std::sync::atomic::AtomicBool, _: &mut dyn FnMut(Progress)| {
                    Ok(Outcome::Cancelled)
                },
            ),
            Rc::clone(&spawn),
            None,
            cx,
        )
    });
    let outcomes: Arc<Mutex<VecDeque<JobOutcome>>> = Arc::default();
    let specs: Arc<Mutex<Vec<TranscribeSpec>>> = Arc::default();
    let tokens: Arc<Mutex<Vec<Arc<CancelToken>>>> = Arc::default();
    let problem: Rc<RefCell<Option<LoadProblem>>> = Rc::default();
    let engine = Engine::new(
        {
            let outcomes = Arc::clone(&outcomes);
            let specs = Arc::clone(&specs);
            let tokens = Arc::clone(&tokens);
            Arc::new(move |spec, token| {
                specs.lock().unwrap().push(spec);
                tokens.lock().unwrap().push(token);
                outcomes
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("a queued outcome")
            })
        },
        {
            let problem = Rc::clone(&problem);
            Rc::new(move || problem.borrow().clone())
        },
    );
    let now = Rc::new(Cell::new(1_000));
    let clock: Clock = {
        let now = Rc::clone(&now);
        Rc::new(move || now.get())
    };
    let controller = cx.new(|cx| {
        Controller::new(
            Rc::clone(&storage),
            mic.clone(),
            models.clone(),
            engine,
            Rc::clone(&spawn),
            clock,
            cx,
        )
    });
    let dictation =
        cx.new(|cx| Dictation::new(Rc::clone(&storage), models.clone(), controller.clone(), cx));
    Rig {
        controller,
        dictation,
        mic,
        models,
        storage,
        work,
        outcomes,
        specs,
        tokens,
        problem,
        mic_backend,
        now,
        _tmp: tmp,
    }
}

/// Runs the two jobs of a stopped dictation: the end of its recording, and its transcription.
pub fn run_speech(rig: &Rig) {
    for _ in 0..2 {
        let job = rig.work.borrow_mut().pop_front().unwrap();
        job();
    }
}

/// Runs the queued worker jobs on this thread and applies their events.
pub fn settle(cx: &mut TestAppContext, rig: &Rig) {
    loop {
        cx.run_until_parked();
        let Some(job) = rig.work.borrow_mut().pop_front() else {
            return;
        };
        job();
    }
}

pub fn say(rig: &Rig, outcome: JobOutcome) {
    rig.outcomes.lock().unwrap().push_back(outcome);
}

pub fn send(cx: &mut TestAppContext, rig: &Rig, event: AppEvent) -> Result<(), String> {
    rig.controller
        .update(cx, |controller, cx| controller.dispatch(event, cx))
}

/// Moves the clock to `ms` and sends the event.
pub fn send_at(cx: &mut TestAppContext, rig: &Rig, ms: u64, event: AppEvent) -> Result<(), String> {
    rig.now.set(ms);
    send(cx, rig, event)
}

pub fn set_gate(cx: &mut TestAppContext, rig: &Rig, gate: hushpen_core::onboarding::KeyGate) {
    rig.controller
        .update(cx, |controller, cx| controller.set_gate(gate, cx));
}

pub fn history_rows(rig: &Rig) -> usize {
    hushpen_store::history::page(&rig.storage.database, "", None, 50)
        .unwrap()
        .rows
        .len()
}

pub fn machine_state(cx: &mut TestAppContext, rig: &Rig) -> State {
    rig.controller
        .read_with(cx, |controller, _| controller.state())
}

pub fn clipboard(cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

pub fn put_on_clipboard(cx: &mut TestAppContext, text: &str) {
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
}

/// The WAV files in the session folder.
pub fn session_wavs(rig: &Rig) -> Vec<PathBuf> {
    std::fs::read_dir(rig.storage.data.sessions_dir())
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .collect()
        })
        .unwrap_or_default()
}

/// The WAV files that history rows keep.
pub fn kept_wavs(rig: &Rig) -> Vec<PathBuf> {
    std::fs::read_dir(rig.storage.data.audio_dir())
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "wav"))
                .collect()
        })
        .unwrap_or_default()
}

/// An inserter that records what it was asked and answers with a scripted report.
pub struct FakeInserter {
    pub target: Mutex<Target>,
    pub script: Mutex<Report>,
    pub calls: Mutex<Vec<(String, Target, Overrides)>>,
    pub panic: std::sync::atomic::AtomicBool,
    /// The targets that an undo key was pressed in.
    pub undos: Mutex<Vec<Target>>,
    pub undo_error: Mutex<Option<UndoError>>,
    /// `undo` and `insert <text>` in the order they happened.
    pub log: Mutex<Vec<String>>,
    /// What the focused app has selected, and how often Command Mode read it.
    pub selected: Mutex<Option<String>>,
    pub selection_reads: std::sync::atomic::AtomicUsize,
    /// How long a selection read takes, as a Cmd+C copy can on macOS.
    pub selection_delay: Mutex<std::time::Duration>,
    /// While set, the next `insert` waits after it settled for a message or 5 s, as the
    /// clipboard restore does.
    pub restore_wait: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    /// What the focused field holds after the paste. `None`: it cannot be read, as a
    /// password field or an app without AXValue.
    pub field: Arc<Mutex<Option<String>>>,
}

/// The pasted-into field of a [`FakeInserter`].
struct FakeField(Arc<Mutex<Option<String>>>);

impl FieldWatch for FakeField {
    fn read(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
}

impl FakeInserter {
    pub fn pasted_into(label: &str, chord: Chord) -> Arc<Self> {
        let mut report = Report::new(label);
        report.outcome = InsertOutcome::Pasted;
        report.chord = Some(chord);
        report.selection = Some(chord.selection());
        report.chord_sent_ms = Some(40);
        report.first_receipt_ms = Some(90);
        report.last_receipt_ms = Some(95);
        report.restore = Restore::Restored;
        Arc::new(Self {
            target: Mutex::new(Target {
                window: Some(7),
                label: label.into(),
                classes: vec![label.into()],
                own: false,
            }),
            script: Mutex::new(report),
            calls: Mutex::default(),
            panic: std::sync::atomic::AtomicBool::new(false),
            undos: Mutex::default(),
            undo_error: Mutex::new(None),
            log: Mutex::default(),
            selected: Mutex::new(None),
            selection_reads: std::sync::atomic::AtomicUsize::new(0),
            selection_delay: Mutex::new(std::time::Duration::ZERO),
            restore_wait: Mutex::new(None),
            field: Arc::default(),
        })
    }
}

impl Inserter for FakeInserter {
    fn target(&self) -> Target {
        self.target.lock().unwrap().clone()
    }

    fn insert(
        &self,
        text: &str,
        target: &Target,
        overrides: &Overrides,
        observe: &mut dyn FnMut(Step<'_>),
    ) -> Report {
        self.log.lock().unwrap().push(format!("insert {text}"));
        self.calls
            .lock()
            .unwrap()
            .push((text.to_owned(), target.clone(), overrides.clone()));
        if self.panic.load(std::sync::atomic::Ordering::SeqCst) {
            panic!("the paste path broke");
        }
        let report = self.script.lock().unwrap().clone();
        if report.chord_sent_ms.is_some() {
            observe(Step::ChordSent(&report));
        }
        observe(Step::Settled(&report));
        let wait = self.restore_wait.lock().unwrap().take();
        if let Some(wait) = wait {
            let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
        }
        observe(Step::Restored(&report));
        report
    }

    fn selection(&self, _target: &Target) -> Option<String> {
        self.selection_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(*self.selection_delay.lock().unwrap());
        self.selected.lock().unwrap().clone()
    }

    fn undo(&self, target: &Target) -> Result<(), UndoError> {
        if hushpen_core::insert::is_terminal(&target.classes) {
            return Err(UndoError::Terminal);
        }
        if target.window != self.target().window {
            return Err(UndoError::FocusChanged);
        }
        if let Some(error) = *self.undo_error.lock().unwrap() {
            return Err(error);
        }
        self.log.lock().unwrap().push("undo".to_owned());
        self.undos.lock().unwrap().push(target.clone());
        Ok(())
    }

    fn watch(&self, _target: &Target) -> Option<Box<dyn FieldWatch>> {
        self.field.lock().unwrap().as_ref()?;
        Some(Box::new(FakeField(Arc::clone(&self.field))))
    }
}

/// Gives the controller of `rig` this inserter, the way `main` does with the system one.
pub fn attach_inserter(cx: &mut TestAppContext, rig: &Rig, inserter: &Arc<FakeInserter>) {
    let inserter: Arc<dyn Inserter> = inserter.clone();
    rig.controller.update(cx, |controller, _| {
        controller.attach_insert(InsertSupport::Ready(inserter));
    });
}
