//! Calls: notices that one started, offers to record it, records both sides, and writes down
//! who said what.
//!
//! The rules live in `hushpen_core::meeting`. This part feeds them once a second, runs what
//! they answer, and keeps the recording: the microphone and the sound of the call go into two
//! files, so "You" and "Other person" need no voice model (the speaker model, when downloaded,
//! tells apart the people of one side; see `voices`). Nothing is recorded before the user says
//! yes, unless they chose Automatic. Window titles and words are never logged.

mod recorder;
mod voices;

pub use recorder::{Heard, Recorder, Track, Tracks, Wanted, system_recorder};
use voices::SpeakerModel;
pub use voices::speaker_library;

use crate::controller::{Blocker, CancelToken, Clock, Controller, monotonic_ms};
use crate::hook;
use crate::import::{ImportRunner, failure_message};
use crate::mic::Mic;
use crate::models::{Models, Spawner};
use crate::storage::Storage;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::{App, Context, Entity};
use hushpen_audio::CaptureError;
use hushpen_core::error::{
    ENGINE_NO_MODEL, ENGINE_NO_SPEECH, HISTORY_WRITE_FAILED, IMPORT_DECODE_FAILED,
};
use hushpen_core::flow_bar::Ask;
use hushpen_core::meeting::notes::{Notes as MeetingNotes, Turn as NamedTurn};
use hushpen_core::meeting::script::{Line, Script, of_call, of_room};
use hushpen_core::meeting::{
    self as rules, Detector, Effect, Mode, Moment, Probe, Prompter, Reply, Snapshot, StopReason,
};
use hushpen_core::os::Os;
use hushpen_core::speakers::Span;
use hushpen_core::{dictionary, language};
use hushpen_engine::{ImportSpec, JobOutcome};
use hushpen_store::history::now_ms;
use hushpen_store::meeting::{self as store, Meeting, State};
use hushpen_store::retention::Schedule;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const MODE_SETTING: &str = "meetings.mode";
/// The apps the user never wants to be asked about: `App::key` to true.
pub const IGNORED_SETTING: &str = "meetings.ignored";
/// The user has seen once that the others should know about a recording.
const TOLD_SETTING: &str = "meetings.told";

/// How often the computer is looked at.
const LOOK: Duration = Duration::from_secs(1);
/// How long the first recording says "Tell the others".
const TELL_MS: u64 = 6_000;
/// A microphone that sends nothing for this long is opened again.
const LOST_MS: u64 = 5_000;
/// A shorter recording was a slip and is not kept.
const SHORTEST_MS: u64 = 2_000;

/// Read only the speakers still referenced by a turn. A retry can leave a
/// previously named speaker with no words in the new transcript.
pub(crate) fn notes_for(
    meeting: &Meeting,
    turns: Vec<store::Turn>,
    speakers: &[store::Speaker],
) -> MeetingNotes {
    let turns = turns
        .into_iter()
        .map(|turn| {
            let speaker = speakers
                .iter()
                .find(|s| s.speaker == turn.speaker)
                .map_or_else(
                    || format!("Speaker {}", turn.speaker),
                    |s| s.shown().to_owned(),
                );
            NamedTurn {
                speaker,
                start_ms: turn.start_ms,
                end_ms: turn.end_ms,
                text: turn.text,
            }
        })
        .collect();
    MeetingNotes::new(
        &meeting.title,
        meeting.started_at,
        meeting.duration_ms,
        turns,
    )
}

const NOT_OPENED: &str = "Only your side was recorded. The computer's sound did not open.";
/// macOS gives silence and no error when the user did not allow the computer's sound, and has no
/// call that tells, so this asks the user to check.
const NOT_ALLOWED: &str =
    "Only your side was recorded. Check that Hushpen may record the computer's sound.";

/// What to tell about a call whose other side is missing. `opened` and `sound` are about the
/// computer's track.
fn one_sided(os: Os, opened: bool, sound: bool) -> Option<&'static str> {
    match (os, opened, sound) {
        (_, false, _) => Some(NOT_OPENED),
        (Os::Mac, true, false) => Some(NOT_ALLOWED),
        _ => None,
    }
}

pub struct Parts {
    pub storage: Rc<Storage>,
    pub controller: Entity<Controller>,
    pub models: Entity<Models>,
    pub mic: Entity<Mic>,
    pub record: Recorder,
    /// Writes down one track.
    pub run: ImportRunner,
    pub spawn: Spawner,
    pub clock: Clock,
}

enum Event {
    /// One second went by. The snapshot is `None` while nobody has to look.
    Look(Option<Snapshot>),
    Opened {
        id: String,
        result: Result<Tracks, CaptureError>,
    },
    Closed {
        meeting: Box<Meeting>,
        /// The length of each track, or why it has none.
        length_ms: Result<u64, CaptureError>,
        /// See [`one_sided`].
        missing: Option<&'static str>,
    },
    Written {
        id: String,
        result: Result<Script, Unwritten>,
    },
}

enum Unwritten {
    Cancelled,
    Failed { code: String, message: String },
}

/// The recording that runs.
struct Live {
    meeting: Meeting,
    /// `None` while the devices open.
    tracks: Option<Tracks>,
    heard: Arc<Heard>,
    since: u64,
    tell: bool,
    /// It ended before the devices were open. The recorder reads it too.
    stop: Arc<AtomicBool>,
    reopened: u64,
}

pub struct Meetings {
    storage: Rc<Storage>,
    controller: Entity<Controller>,
    models: Entity<Models>,
    mic: Entity<Mic>,
    record: Recorder,
    run: ImportRunner,
    spawn: Spawner,
    clock: Clock,
    events: UnboundedSender<Event>,
    /// Tells the thread of the probe whether to look, and whether to report at all.
    looking: Arc<AtomicBool>,
    ticking: Arc<AtomicBool>,
    detector: Detector,
    prompter: Prompter,
    /// The process of the call that is on.
    process: Option<u32>,
    offer: bool,
    /// The bar asks whether to stop.
    stopping: bool,
    live: Option<Live>,
    /// Recordings whose files are closing.
    closing: usize,
    writing: Option<(String, Arc<CancelToken>)>,
    sweeps: Schedule,
    /// A recording may wait to be written down.
    waiting: bool,
    refusal: Option<String>,
    /// The same words for the Notes page, where they stay until the next recording.
    problem: Option<String>,
    revision: u64,
}

impl Meetings {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        let (events, queue) = unbounded();
        cx.spawn(async move |this, cx| {
            let mut queue = queue;
            while let Some(event) = queue.next().await {
                if this.update(cx, |me, cx| me.handle(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut meetings = Self {
            storage: parts.storage,
            controller: parts.controller,
            models: parts.models,
            mic: parts.mic,
            record: parts.record,
            run: parts.run,
            spawn: parts.spawn,
            clock: parts.clock,
            events,
            looking: Arc::default(),
            ticking: Arc::default(),
            detector: Detector::default(),
            prompter: Prompter::default(),
            process: None,
            offer: false,
            stopping: false,
            live: None,
            closing: 0,
            writing: None,
            sweeps: Schedule::default(),
            waiting: true,
            refusal: None,
            problem: None,
            revision: 0,
        };
        // A model that finishes loading unblocks the recordings that wait for it.
        let controller = meetings.controller.clone();
        cx.observe(&controller, |me, _, cx| {
            if me.waiting {
                me.write_next(cx);
            }
        })
        .detach();
        meetings.recover();
        meetings.sweep();
        meetings.follow_mode();
        meetings
    }

    /// A crash can leave a recording open: its files get their real length and wait to be
    /// written down.
    fn recover(&mut self) {
        let db = &self.storage.database;
        let open: Vec<Meeting> = self.read_list();
        for mut meeting in open.into_iter().filter(|m| m.state == State::Recording) {
            let root = self.storage.data.root();
            let samples = [&meeting.mic_path, &meeting.system_path]
                .into_iter()
                .flatten()
                .filter_map(|path| hushpen_audio::session::repair(&root.join(path)).ok()?)
                .max()
                .unwrap_or(0);
            meeting.duration_ms = i64::try_from(samples / 16).unwrap_or(0);
            let saved = if samples == 0 {
                store::delete(db, root, &meeting.id).map(|_| ())
            } else {
                store::save(db, &meeting)
            };
            if let Err(error) = saved {
                log::warn!("a meeting was not recovered: {error}");
            }
        }
        if let Err(error) = store::recover(db) {
            log::warn!("the meetings were not recovered: {error}");
        }
    }

    /// Looks at the computer once a second on its own thread. Without a probe (a system that
    /// has none yet) a recording started by hand still works.
    pub fn watch(&mut self, probe: impl FnOnce() -> Option<Box<dyn Probe>> + Send + 'static) {
        let events = self.events.clone();
        let (looking, ticking) = (Arc::clone(&self.looking), Arc::clone(&self.ticking));
        let started = std::thread::Builder::new()
            .name("hushpen-meetings".into())
            .spawn(move || {
                let mut probe = probe();
                for second in 1_u64.. {
                    std::thread::sleep(LOOK);
                    if events.is_closed() {
                        break;
                    }
                    let look = looking.load(Ordering::Relaxed);
                    let seen = probe.as_mut().filter(|_| look).map(|p| p.snapshot());
                    // The daily clean-up runs with the detection off too.
                    // While off, re-read the mode without probing the microphone.
                    let tick = !look || ticking.load(Ordering::Relaxed) || second % 3_600 == 0;
                    if (seen.is_some() || tick) && events.unbounded_send(Event::Look(seen)).is_err()
                    {
                        break;
                    }
                }
            });
        if let Err(error) = started {
            log::warn!("calls are not noticed: {error}");
        }
    }

    pub fn mode(&self) -> Mode {
        let stored = self.storage.settings.get(MODE_SETTING);
        stored
            .and_then(|value| value.as_str().map(Mode::from_key))
            .unwrap_or_default()
    }

    /// Reads the mode again. The probe rests while detection is off and nothing records.
    fn follow_mode(&mut self) {
        let recording = self.live.is_some();
        let on = self.mode() != Mode::Off || recording;
        self.looking.store(on, Ordering::Relaxed);
        self.ticking.store(recording, Ordering::Relaxed);
    }

    fn handle(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Look(seen) => self.look(seen.as_ref(), cx),
            Event::Opened { id, result } => self.opened(&id, result, cx),
            Event::Closed {
                meeting,
                length_ms,
                missing,
            } => self.closed(*meeting, length_ms, missing, cx),
            Event::Written { id, result } => self.written(&id, result, cx),
        }
    }

    fn refresh_detection(
        &mut self,
        now: u64,
        mode: Mode,
        cx: &mut Context<Self>,
    ) -> impl Fn(rules::App) -> bool + use<> {
        let ignored = self
            .storage
            .settings
            .get(IGNORED_SETTING)
            .unwrap_or_default();
        let allowed = move |app: rules::App| {
            mode != Mode::Off && ignored.get(app.key()).and_then(Value::as_bool) != Some(true)
        };
        let disabled = self.detector.current().filter(|app| !allowed(*app));
        if !self.recording()
            && let Some(app) = disabled
        {
            let effect = self
                .prompter
                .call(now, rules::Event::Ended { app }, mode, true);
            self.run_effect(effect, cx);
            cx.notify();
        }
        if (mode == Mode::Off || disabled.is_some()) && !self.recording() {
            self.detector = Detector::default();
            self.process = None;
        }
        allowed
    }

    /// Runs once a second.
    pub(crate) fn look(&mut self, seen: Option<&Snapshot>, cx: &mut Context<Self>) {
        let now = (self.clock)();
        let mode = self.mode();
        let allowed = self.refresh_detection(now, mode, cx);
        if let Some(seen) = seen
            && let Some(event) = self.detector.update_allowed(now, seen, &allowed)
        {
            let app = match event {
                rules::Event::Started { app, .. } => {
                    self.process = self.detector.process();
                    hook::record_event("meeting", &format!("call {}", app.key()));
                    app
                }
                rules::Event::Ended { app } => {
                    self.process = None;
                    hook::record_event("meeting", &format!("call-ended {}", app.key()));
                    app
                }
            };
            let effect = self.prompter.call(now, event, mode, !allowed(app));
            self.run_effect(effect, cx);
            // The tray offers a call, so it draws its menu again.
            cx.notify();
        }
        let moment = Moment {
            dictating: self.controller.read(cx).phase().busy(),
            speech: self.live.as_ref().is_some_and(|live| live.heard.speech()),
        };
        let effect = self.prompter.update(now, moment);
        self.run_effect(effect, cx);
        self.keep_microphone(now, cx);
        if self.live.is_some() {
            cx.notify();
        }
        if self.sweeps.wait(now_ms()).is_zero() {
            self.sweep();
        }
        self.follow_mode();
    }

    /// Removes the sound of old meetings, once a day.
    fn sweep(&mut self) {
        self.sweeps.ran(now_ms());
        let (db, root) = (&self.storage.database, self.storage.data.root());
        match store::sweep(db, root, now_ms(), store::SOUND_BYTES) {
            Ok(0) => {}
            Ok(removed) => {
                self.revision += 1;
                hook::record_event("meeting", &format!("sound-swept {removed}"));
            }
            Err(error) => log::warn!("the sound of old meetings was not removed: {error}"),
        }
    }

    fn run_effect(&mut self, effect: Option<Effect>, cx: &mut Context<Self>) {
        match effect {
            None => return,
            Some(Effect::Offer(_)) => self.offer = true,
            Some(Effect::Withdraw) => (self.offer, self.stopping) = (false, false),
            Some(Effect::Record(app)) => {
                self.offer = false;
                self.open(app, cx);
            }
            Some(Effect::AskStop(_)) => self.stopping = true,
            Some(Effect::Stop(reason)) => {
                self.stopping = false;
                hook::record_event("meeting", &format!("stop {reason:?}"));
                if reason == StopReason::TooLong {
                    self.say("The recording stopped. A meeting can be 2 hours long at most.");
                }
                self.close(cx);
            }
        }
        cx.notify();
    }

    /// Shows a message on the bar once, and on the Notes page until the next recording.
    fn say(&mut self, message: &str) {
        self.refusal = Some(message.to_owned());
        self.problem = Some(message.to_owned());
    }

    fn open(&mut self, app: Option<rules::App>, cx: &mut Context<Self>) {
        // A stop during device setup still needs the opening callback to finish its files.
        // Automatic starts also have to respect a move of the data folder.
        if self.live.is_some() || self.storage.moving.get() {
            self.prompter.failed();
            self.refusal = Some(if self.live.is_some() {
                "The previous recording is still stopping. Try again in a moment.".into()
            } else {
                "The data folder is moving. Record again when it is done.".into()
            });
            return;
        }
        self.problem = None;
        let title = app.map_or("Meeting", rules::App::title);
        let system = hushpen_audio::system_sound::supported();
        let meeting = store::begin(app.map(rules::App::key), title, system, now_ms());
        if let Err(error) = store::save(&self.storage.database, &meeting) {
            log::error!("{HISTORY_WRITE_FAILED} the meeting was not saved: {error}");
            self.fail_open("The recording could not be saved.", cx);
            return;
        }
        let path = |path: &Option<String>| {
            let relative = path.as_deref()?;
            Some(self.storage.data.root().join(relative))
        };
        let heard = Arc::new(Heard::default());
        let stop = Arc::new(AtomicBool::new(false));
        let wanted = Wanted {
            device: self.mic.read(cx).device_id(),
            process: self.process,
            you: path(&meeting.mic_path).unwrap_or_default(),
            them: path(&meeting.system_path),
            heard: Arc::clone(&heard),
            stop: Arc::clone(&stop),
        };
        let now = (self.clock)();
        let id = meeting.id.clone();
        self.live = Some(Live {
            meeting,
            tracks: None,
            heard,
            since: now,
            tell: !self.flag(TOLD_SETTING),
            stop,
            reopened: now,
        });
        self.revision += 1;
        self.follow_mode();
        hook::record_event("meeting", "record");
        let (record, events) = (Arc::clone(&self.record), self.events.clone());
        let opening = id.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let result = record(wanted);
            let _ = events.unbounded_send(Event::Opened {
                id: opening,
                result,
            });
        }));
        if let Err(error) = spawned {
            self.opened(&id, Err(error.into()), cx);
        }
    }

    fn opened(&mut self, id: &str, result: Result<Tracks, CaptureError>, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut().filter(|live| live.meeting.id == id) else {
            return;
        };
        match result {
            Ok(tracks) => {
                // The computer's sound could not be opened, so its file will never be there.
                if tracks.them.is_none() && live.meeting.system_path.take().is_some() {
                    if let Err(error) = store::save(&self.storage.database, &live.meeting) {
                        log::warn!("the meeting was not saved: {error}");
                    }
                    self.revision += 1;
                }
                live.tracks = Some(tracks);
                if live.stop.load(Ordering::SeqCst) {
                    self.close(cx);
                } else if live.tell
                    && let Err(error) = self
                        .storage
                        .settings
                        .set_internal(TOLD_SETTING, json!(true))
                {
                    log::warn!("a setting was not saved: {error}");
                }
            }
            Err(error) => {
                log::warn!("{error}");
                let id = id.to_owned();
                self.live = None;
                let (db, root) = (&self.storage.database, self.storage.data.root());
                if let Err(error) = store::delete(db, root, &id) {
                    log::warn!("an empty meeting was not removed: {error}");
                }
                self.fail_open(&crate::mic::start_message(&error), cx);
            }
        }
    }

    fn fail_open(&mut self, message: &str, cx: &mut Context<Self>) {
        self.prompter.failed();
        self.stopping = false;
        self.say(message);
        self.revision += 1;
        self.follow_mode();
        hook::record_event("meeting", "record-failed");
        cx.notify();
    }

    /// Opens the microphone again after it went away or the user chose another one.
    fn keep_microphone(&mut self, now: u64, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        let Some(tracks) = &mut live.tracks else {
            return;
        };
        let silent = monotonic_ms().saturating_sub(live.heard.microphone());
        if silent < LOST_MS || now.saturating_sub(live.reopened) < LOST_MS {
            return;
        }
        live.reopened = now;
        hook::record_event("meeting", "microphone-reopened");
        let device = self.mic.read(cx).device_id();
        if let Err(error) = tracks.you.reopen(&device) {
            log::warn!("{error}");
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        if live.tracks.is_none() {
            live.stop.store(true, Ordering::SeqCst);
            return;
        }
        let Some(live) = self.live.take() else { return };
        let Some(tracks) = live.tracks else { return };
        self.closing += 1;
        let events = self.events.clone();
        let meeting = Box::new(live.meeting);
        // Without a call, such as in a room, a silent computer is no surprise. Neither is it after
        // a stop that came before the sound was open.
        let missing = (meeting.app.is_some() && !live.stop.load(Ordering::SeqCst))
            .then(|| {
                one_sided(
                    Os::current(),
                    meeting.system_path.is_some(),
                    live.heard.computer(),
                )
            })
            .flatten();
        // Closing waits for the end of the sound, so it runs off the main thread.
        let spawned = (self.spawn)(Box::new(move || {
            let length_ms = tracks.stop();
            let _ = events.unbounded_send(Event::Closed {
                meeting,
                length_ms,
                missing,
            });
        }));
        if let Err(error) = spawned {
            // The files are on disk, so the next start of the app recovers them.
            log::error!("a recording could not be closed: {error}");
            self.closing -= 1;
        }
        self.revision += 1;
        self.follow_mode();
        cx.notify();
    }

    fn closed(
        &mut self,
        mut meeting: Meeting,
        length_ms: Result<u64, CaptureError>,
        missing: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.closing -= 1;
        self.revision += 1;
        if let Some(missing) = missing
            && length_ms.as_ref().is_ok_and(|ms| *ms >= SHORTEST_MS)
        {
            self.say(missing);
        }
        let (db, root) = (&self.storage.database, self.storage.data.root());
        // The user can rename a recording before its audio devices close.
        if let Ok(Some(saved)) = store::get(db, &meeting.id) {
            meeting.title = saved.title;
        }
        let saved = match length_ms {
            Ok(ms) if ms < SHORTEST_MS => store::delete(db, root, &meeting.id).map(|_| ()),
            Ok(ms) => {
                meeting.duration_ms = i64::try_from(ms).unwrap_or(0);
                meeting.state = State::Waiting;
                store::save(db, &meeting)
            }
            Err(error) => {
                log::error!("{error}");
                meeting.state = State::Failed;
                meeting.error = Some("The recording file could not be closed.".to_owned());
                store::save(db, &meeting)
            }
        };
        if let Err(error) = saved {
            log::error!("{HISTORY_WRITE_FAILED} the meeting was not saved: {error}");
        }
        self.write_next(cx);
        cx.notify();
    }

    /// Writes down the oldest meeting that waits, one at a time.
    pub fn write_next(&mut self, cx: &mut Context<Self>) {
        self.waiting = true;
        if self.writing.is_some() || self.live.is_some() || self.blocker(cx).is_some() {
            return;
        }
        let mut waiting = self.read_list().into_iter().rev();
        let Some(meeting) = waiting.find(|m| m.state == State::Waiting) else {
            self.waiting = false;
            return;
        };
        let model = self.models.read(cx).effective();
        let entries = crate::dictionary::dictation_entries(&self.storage);
        let stored = self
            .storage
            .settings
            .get(crate::controller::LANGUAGE_SETTING);
        let spoken = stored
            .and_then(|value| value.as_str().map(str::to_owned))
            .filter(|code| code != language::AUTO && language::is_setting_value(code));
        let track = |path: &Option<String>| {
            let path = self.storage.data.root().join(path.as_deref()?);
            path.is_file().then_some(path)
        };
        let job = Job {
            you: track(&meeting.mic_path),
            them: track(&meeting.system_path),
            language: spoken,
            prompt: dictionary::prompt_for_model(&model, &entries),
            run: Arc::clone(&self.run),
            token: Arc::new(CancelToken::default()),
            speakers: self.models.read(cx).speaker_model().map(SpeakerModel::new),
        };
        let id = meeting.id.clone();
        self.writing = Some((id.clone(), Arc::clone(&job.token)));
        hook::record_event("meeting", "write");
        let events = self.events.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let result = job.write();
            let _ = events.unbounded_send(Event::Written { id, result });
        }));
        if let Err(error) = spawned {
            log::warn!("a meeting could not be written down: {error}");
            self.writing = None;
            self.not_written(&meeting.id, "The transcription could not start. Try again.");
        }
        self.revision += 1;
        cx.notify();
    }

    /// Why a recording cannot be written down now. It waits until it can.
    pub fn blocker(&self, cx: &App) -> Option<Blocker> {
        let mut blocker = self.controller.read(cx).blocker(cx)?;
        if blocker.code == ENGINE_NO_MODEL {
            blocker.message =
                "Download a speech model in Models to transcribe this meeting.".to_owned();
        }
        Some(blocker)
    }

    fn not_written(&mut self, id: &str, message: &str) {
        let db = &self.storage.database;
        let failed = store::get(db, id).and_then(|found| match found {
            Some(mut meeting) => {
                meeting.state = State::Failed;
                meeting.error = Some(message.to_owned());
                store::save(db, &meeting)
            }
            None => Ok(()),
        });
        if let Err(error) = failed {
            log::error!("{HISTORY_WRITE_FAILED} the meeting was not saved: {error}");
        }
        self.revision += 1;
        hook::record_event("meeting", "write-failed");
    }

    fn written(&mut self, id: &str, result: Result<Script, Unwritten>, cx: &mut Context<Self>) {
        self.writing = None;
        match result {
            // A deleted meeting stops its own job.
            Err(Unwritten::Cancelled) => {}
            Err(Unwritten::Failed { code, message }) => {
                log::warn!("{code} a meeting was not written down");
                self.not_written(id, &message);
            }
            Ok(script) => {
                let ms = |ms: u64| i64::try_from(ms).unwrap_or(i64::MAX);
                let turns: Vec<store::Turn> = script
                    .said
                    .into_iter()
                    .map(|said| store::Turn {
                        start_ms: ms(said.span.start_ms),
                        end_ms: ms(said.span.end_ms),
                        speaker: said.speaker as i64,
                        text: said.text,
                    })
                    .collect();
                let speakers: Vec<(i64, String)> = script
                    .speakers
                    .into_iter()
                    .map(|(number, name)| (number as i64, name))
                    .collect();
                let db = &self.storage.database;
                if let Err(error) = store::write_down(db, id, &turns, &speakers) {
                    log::error!("{HISTORY_WRITE_FAILED} a meeting was not saved: {error}");
                    self.not_written(id, "The transcript could not be saved.");
                } else {
                    if let Err(error) = self.suggest_title(id, turns) {
                        log::warn!("the meeting title could not be saved: {error}");
                    }
                    self.controller
                        .update(cx, |controller, cx| controller.history_changed(cx));
                    hook::record_event("meeting", "written");
                }
            }
        }
        self.revision += 1;
        self.write_next(cx);
        cx.notify();
    }

    fn suggest_title(&self, id: &str, turns: Vec<store::Turn>) -> hushpen_store::Result<()> {
        let db = &self.storage.database;
        let Some(mut meeting) = store::get(db, id)? else {
            return Ok(());
        };
        let default = meeting
            .app
            .as_deref()
            .and_then(rules::App::from_key)
            .map_or("Meeting", rules::App::title);
        if meeting.title == default && !turns.is_empty() {
            meeting.title.clear();
            let notes = notes_for(&meeting, turns, &store::speakers(db, id)?);
            store::rename(db, id, &notes.title)?;
        }
        Ok(())
    }

    fn read_list(&self) -> Vec<Meeting> {
        store::list(&self.storage.database).unwrap_or_else(|error| {
            log::warn!("the meetings could not be read: {error}");
            Vec::new()
        })
    }

    fn flag(&self, key: &str) -> bool {
        let stored = self.storage.settings.get(key);
        stored.and_then(|value| value.as_bool()).unwrap_or(false)
    }

    /// What the flow bar shows.
    pub fn ask(&self) -> Option<Ask> {
        if let Some(live) = self
            .live
            .as_ref()
            .filter(|live| !live.stop.load(Ordering::SeqCst))
        {
            if self.stopping {
                return Some(Ask::StillRecording);
            }
            let ms = (self.clock)().saturating_sub(live.since);
            return Some(Ask::Recording {
                seconds: u32::try_from(ms / 1_000).unwrap_or(u32::MAX),
                tell: live.tell && ms < TELL_MS,
            });
        }
        self.offer
            .then(|| self.prompter.open().map(Ask::Record))
            .flatten()
    }

    /// The buttons of [`Self::ask`]: `yes` is the right one.
    pub fn answer(&mut self, shown: Ask, yes: bool, cx: &mut Context<Self>) {
        // A second click on Record must not stop the recording it just started.
        // The elapsed time on a valid Stop button can change between frames.
        let Some(current) = self.ask() else { return };
        let reply = match (shown, current, yes) {
            (Ask::Record(a), Ask::Record(b), true) if a == b => Reply::Record,
            (Ask::Record(a), Ask::Record(b), false) if a == b => Reply::NotNow,
            (Ask::StillRecording, Ask::StillRecording, false) => Reply::KeepOn,
            (Ask::StillRecording, Ask::StillRecording, true)
            | (Ask::Recording { .. }, Ask::Recording { .. }, true) => Reply::Stop,
            _ => return,
        };
        self.reply(reply, cx);
    }

    /// The tray entry and the button of the Notes page.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let reply = if self.recording() {
            Reply::Stop
        } else {
            Reply::Record
        };
        self.reply(reply, cx);
    }

    fn reply(&mut self, reply: Reply, cx: &mut Context<Self>) {
        let now = (self.clock)();
        // A bar or tray action can arrive between a settings change and the next probe.
        if reply == Reply::Record
            && let Some(app) = self.prompter.open()
        {
            let allowed = self.refresh_detection(now, self.mode(), cx);
            if !allowed(app) {
                return;
            }
        }
        let effect = self.prompter.reply(now, reply);
        self.run_effect(effect, cx);
    }

    pub fn recording(&self) -> bool {
        self.prompter.recording()
    }

    /// The call that can be recorded now, for the words of the tray entry.
    pub fn open_call(&self) -> Option<rules::App> {
        self.prompter.open()
    }

    /// Why the last recording did not start, once.
    pub fn take_refusal(&mut self) -> Option<String> {
        self.refusal.take()
    }

    /// Why the last recording did not start or stopped by itself.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// [`Self::problem`] is one that the user can fix in the privacy settings of macOS.
    pub fn sound_not_allowed(&self) -> bool {
        self.problem() == Some(NOT_ALLOWED)
    }

    /// True while a recording or its transcript could be lost, such as in a move of the data
    /// folder.
    pub fn busy(&self) -> bool {
        self.live.is_some() || self.closing > 0 || self.writing.is_some()
    }

    pub fn writing(&self) -> Option<&str> {
        self.writing.as_ref().map(|(id, _)| id.as_str())
    }

    /// Counts the changes, so a page reads the list again.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Writes a failed meeting down again.
    pub fn retry(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let db = &self.storage.database;
        let found = store::get(db, id).map_err(|error| error.to_string())?;
        let mut meeting = found.ok_or("This meeting was deleted.")?;
        if meeting.state != State::Failed {
            return Err(
                "This meeting has not failed, so there is nothing to try again.".to_owned(),
            );
        }
        meeting.state = State::Waiting;
        meeting.error = None;
        store::save(db, &meeting).map_err(|error| error.to_string())?;
        self.revision += 1;
        self.write_next(cx);
        cx.notify();
        Ok(())
    }

    /// Removes a meeting with its sound and its words.
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.live.as_ref().is_some_and(|live| live.meeting.id == id) {
            return Err("Stop the recording first.".to_owned());
        }
        if let Some((_, token)) = self.writing.as_ref().filter(|(writing, _)| writing == id) {
            token.cancel();
        }
        let (db, root) = (&self.storage.database, self.storage.data.root());
        store::delete(db, root, id).map_err(|error| error.to_string())?;
        self.controller
            .update(cx, |controller, cx| controller.history_changed(cx));
        self.revision += 1;
        hook::record_event("meeting", "deleted");
        cx.notify();
        Ok(())
    }

    /// The app quits: the files are closed now, and the next start writes them down.
    pub fn quit(&mut self) {
        if let Some((_, token)) = self.writing.take() {
            token.cancel();
        }
        let Some(live) = self.live.take() else { return };
        let Some(tracks) = live.tracks else {
            // The recorder closes the microphone, and the next start recovers its file.
            live.stop.store(true, Ordering::SeqCst);
            return;
        };
        match tracks.stop() {
            Ok(ms) => {
                let mut meeting = live.meeting;
                if let Ok(Some(saved)) = store::get(&self.storage.database, &meeting.id) {
                    meeting.title = saved.title;
                }
                meeting.duration_ms = i64::try_from(ms).unwrap_or(0);
                meeting.state = State::Waiting;
                if let Err(error) = store::save(&self.storage.database, &meeting) {
                    log::error!("{HISTORY_WRITE_FAILED} the meeting was not saved: {error}");
                }
            }
            Err(error) => log::error!("{error}"),
        }
    }

    /// `hookctl state` section `meetings`. No titles and no words.
    pub fn state_json(&self) -> Value {
        json!({
            "recording": self.recording(),
            "offer": self.offer,
            "call": self.detector.current().map(rules::App::key),
            "ask": self.ask().map(Ask::key),
            "writing": self.writing.is_some(),
        })
    }
}

/// Writes one meeting down, on a worker thread.
struct Job {
    you: Option<PathBuf>,
    them: Option<PathBuf>,
    language: Option<String>,
    prompt: Option<String>,
    run: ImportRunner,
    token: Arc<CancelToken>,
    /// `None` while no speaker model is downloaded.
    speakers: Option<SpeakerModel>,
}

/// The failure that another try cannot help.
pub(crate) const RECORDING_DELETED: &str = "The recording of this meeting was deleted.";

impl Job {
    fn write(self) -> Result<Script, Unwritten> {
        if self.you.is_none() && self.them.is_none() {
            return Err(Unwritten::Failed {
                code: HISTORY_WRITE_FAILED.to_owned(),
                message: RECORDING_DELETED.to_owned(),
            });
        }
        let (you, room) = self.lines(self.you.as_deref())?;
        let (them, speech) = self.lines(self.them.as_deref())?;
        // The voices only number the speakers, so the words are kept without them.
        let voices = |path: Option<&Path>, speech: &[Span]| {
            let stop = || self.token.is_cancelled();
            voices::who(self.speakers.as_ref(), path?, speech, &stop)
                .map_err(|error| log::warn!("the voices were not told apart: {error}"))
                .ok()
        };
        // Words from the computer make it a call. Without them it is people in one room, or a
        // computer that gave no sound, and "You" would be wrong for everybody else.
        let heard = them.iter().any(|line| !line.text.is_empty());
        let script = if let Some(path) = self.them.as_ref().filter(|_| heard) {
            let turns = voices(Some(path), &speech).unwrap_or_default();
            let mut loud = self
                .you
                .as_ref()
                .and_then(|you| voices::Loudness::open(you, path).ok());
            of_call(you, them, &turns, |span| {
                loud.as_mut().is_some_and(|loud| loud.them(span))
            })
        } else {
            let turns = voices(self.you.as_deref(), &room).unwrap_or_default();
            of_room(you, &turns)
        };
        if self.token.is_cancelled() {
            return Err(Unwritten::Cancelled);
        }
        if script.said.is_empty() {
            return Err(Unwritten::Failed {
                code: ENGINE_NO_SPEECH.to_owned(),
                message: "No speech was heard in this meeting.".to_owned(),
            });
        }
        Ok(script)
    }

    /// The lines of one track, and where it has speech.
    fn lines(&self, path: Option<&Path>) -> Result<(Vec<Line>, Vec<Span>), Unwritten> {
        let Some(path) = path else {
            return Ok(Default::default());
        };
        let broken = |error: hound::Error| {
            log::warn!("a track could not be read: {error}");
            Unwritten::Failed {
                code: IMPORT_DECODE_FAILED.to_owned(),
                message: "The recording file of this meeting could not be read.".to_owned(),
            }
        };
        let speech = voices::speech(path, &|| self.token.is_cancelled()).map_err(broken)?;
        let part = path.with_extension("part.wav");
        let mut lines = Vec::new();
        let result = voices::stretches(&speech).into_iter().try_for_each(|span| {
            voices::copy(path, span, &part).map_err(broken)?;
            lines.extend(self.stretch(&part, span.start_ms)?);
            Ok(())
        });
        if let Err(error) = std::fs::remove_file(&part)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("a part of a track was not removed: {error}");
        }
        result.map(|()| (lines, speech))
    }

    fn stretch(&self, path: &Path, start_ms: u64) -> Result<Vec<Line>, Unwritten> {
        if self.token.is_cancelled() {
            return Err(Unwritten::Cancelled);
        }
        let spec = ImportSpec {
            path: path.to_owned(),
            language: self.language.clone(),
            prompt: self.prompt.clone(),
            translate: false,
        };
        match (self.run)(spec, Arc::new(|_| {}), Arc::clone(&self.token)) {
            JobOutcome::Done(done) => Ok(done
                .segments
                .into_iter()
                .map(|segment| Line {
                    span: Span::new(start_ms + segment.start_ms, start_ms + segment.end_ms),
                    text: hushpen_core::transcript::strip_blank_markers(&segment.text)
                        .trim()
                        .to_owned(),
                })
                .collect()),
            JobOutcome::Cancelled => Err(Unwritten::Cancelled),
            // One side can stay silent for the whole call.
            JobOutcome::Failed(failure) if failure.code == ENGINE_NO_SPEECH => Ok(Vec::new()),
            JobOutcome::Failed(failure) => Err(Unwritten::Failed {
                message: failure_message(&failure.code, &failure.detail),
                code: failure.code,
            }),
        }
    }
}

#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod tests;
