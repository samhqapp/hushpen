//! Read aloud: typed text, a `.txt` or `.md` file, or the selection the read-aloud shortcut
//! takes, spoken by Kokoro, Phonon or NeuTTS. The audio plays while the rest is still being
//! spoken, and it exports as a WAV. The voice, the voices blended into it with their weights, the speed, and the format
//! the user picks are kept in settings. Each text of Talk back that is spoken to the end goes in
//! History as a row of kind `read`, with its audio while the audio retention keeps it.

mod deck;
pub mod page;
pub mod panel;
mod reader;
mod recent;

use crate::history::export::{default_directory, shown_path};
use crate::history::save_dialog;
use crate::hook;
use crate::models::{Models, Spawner};
use crate::storage::Storage;
use crate::tts_host::VoiceModel;
use deck::{Audio, Deck, Job, Pieces, Timeline};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::component::input::TextareaState;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle};
use hushpen_audio::Player;
use hushpen_core::catalog::ModelKind;
use hushpen_core::error::{
    HISTORY_WRITE_FAILED, SPEECH_NO_TEXT, SPEECH_TEXT_TOO_LONG, SPEECH_TEXT_UNREADABLE,
    SPEECH_UNAVAILABLE, SPEECH_VOICE_MISSING,
};
use hushpen_core::kokoro::{
    DEFAULT_MIX_WEIGHT, DEFAULT_VOICE, KokoroVoice, MIX_MAX_VOICES, MIX_WEIGHTS, VOICES, VoiceMix,
    find_voice,
};
use hushpen_core::language;
use hushpen_core::models::ModelState;
use hushpen_core::neutts::{self, NeuTtsVoice};
use hushpen_core::phonon::{self, PhononVoice};
use hushpen_speech::{
    MAX_SPEED, MIN_SPEED, SAMPLE_RATE, SpeechEngine, SpeechError, SpeechEvent, TextFormat, Voice,
    prepare, read_text_file, synthesize,
};
use hushpen_store::history::{self, Facts, Row};
use hushpen_store::voices::{Library, VoiceEntry};
pub use recent::Recent;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

/// The way the read-aloud shortcut reaches this player: the selection goes into the text
/// area and plays.
pub fn speaker(read: &Entity<ReadAloud>) -> crate::controller::Speaker {
    let (playing, starting) = (read.clone(), read.clone());
    let (stop, speak) = (read.clone(), read.clone());
    crate::controller::Speaker {
        playing: Rc::new(move |cx| playing.read(cx).playing()),
        starting: Rc::new(move |cx| starting.read(cx).starting()),
        stop: Rc::new(move |cx| stop.update(cx, |read, cx| read.stop(cx))),
        speak: Rc::new(move |text, cx| {
            speak.update(cx, |read, cx| {
                read.set_text(&text, TextFormat::Plain, cx);
                read.play(cx)
            })
        }),
    }
}

pub const SPEED_SETTING: &str = "readAloud.speed";
/// The voice model: [`VoiceModel::key`].
pub const MODEL_SETTING: &str = "readAloud.model";
/// The Phonon voice; empty for [`phonon::DEFAULT_VOICE`].
pub const PHONON_VOICE_SETTING: &str = "readAloud.voice.phonon";
/// The NeuTTS voice, its own or one the user made; empty for [`neutts::DEFAULT_VOICE`].
pub const NEUTTS_VOICE_SETTING: &str = "readAloud.voice.neutts";
/// The Kokoro voice; empty for [`DEFAULT_VOICE`].
pub const VOICE_SETTING: &str = "readAloud.voice.kokoro";
/// The voices blended into the chosen one with their weights, `am_adam:50+bf_emma:25`; empty
/// for none.
pub const BLEND_SETTING: &str = "readAloud.voice.kokoroBlend";
/// The weight of the chosen voice in a blend.
pub const WEIGHT_SETTING: &str = "readAloud.voice.kokoroWeight";
/// One step of a weight slider.
const WEIGHT_STEP: u8 = 5;
/// What Preview reads.
pub const PREVIEW_TEXT: &str = "Hello! This is how Hushpen reads your text aloud.";

/// How often the thread that carries a synthesis looks for a Stop between two chunks.
const STOP_POLL: Duration = Duration::from_millis(100);
/// How often the view repaints while audio plays, so Stop turns back into Play at the end.
const PLAYING_TICK: Duration = Duration::from_millis(250);

/// How long a changed voice or speed rests before a running read takes it, so a drag along the
/// speed slider starts one voice and not twenty.
const SETTLE: Duration = Duration::from_millis(350);
/// How far the two skip buttons go.
pub const SKIP_MS: i64 = 10_000;

/// What Read aloud asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadRequest {
    /// The voice model is not downloaded: open Models.
    OpenModels,
    /// Open the voices the user made, or the page that makes the first one.
    OpenVoices,
    /// A read went into the history, so History reads its list again.
    Saved,
}

/// A read failed after it started, in words, for the flow bar of a shortcut read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFailed(pub String);

/// A voice of NeuTTS as the menu shows it: one of the model's own, or one the user made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeuVoice {
    pub id: String,
    pub name: String,
    /// `French, female`, or `French, cloned`.
    pub group: String,
    pub language: String,
}

impl From<&NeuTtsVoice> for NeuVoice {
    fn from(voice: &NeuTtsVoice) -> Self {
        Self {
            id: voice.id.to_owned(),
            name: voice.name.to_owned(),
            group: voice.group.to_owned(),
            language: voice.language.to_owned(),
        }
    }
}

impl From<&VoiceEntry> for NeuVoice {
    fn from(voice: &VoiceEntry) -> Self {
        let language = &voice.reference.language;
        Self {
            id: voice.id.clone(),
            name: voice.name.clone(),
            group: format!("{}, cloned", language::name(language).unwrap_or(language)),
            language: language.clone(),
        }
    }
}

/// The pop-up list that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Model,
    Voice,
    /// The voice of this place in the blend, from 0.
    Blend(usize),
}

/// What is spoken: when any of it changes, audio made before no longer fits.
#[derive(Debug, Clone, PartialEq)]
struct Request {
    model: VoiceModel,
    text: String,
    voice: Option<String>,
    speed: f32,
}

/// What a new synthesis starts with.
struct Begin {
    play: bool,
    export_to: Option<PathBuf>,
    /// The sound of the words before the first new one, with what it says about the text.
    kept: Option<(Vec<f32>, Pieces, usize)>,
    /// The word to go to once it is spoken.
    jump: Option<usize>,
}

impl Begin {
    fn playing() -> Self {
        Self {
            play: true,
            export_to: None,
            kept: None,
            jump: None,
        }
    }
}

enum ReadEvent {
    Voices(VoiceModel, Result<Vec<Voice>, SpeechError>),
    Speech {
        job: u64,
        event: SpeechEvent,
    },
    /// The WAV of an export is on disk, or why it is not.
    Exported {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// The audio of a finished read is on disk or not, and its History row can go in.
    Kept {
        row: Box<Row>,
        file: PathBuf,
        written: bool,
    },
    /// The sound of an earlier read is in memory, or why it is not.
    Opened(Box<recent::Opened>),
}

pub struct Parts {
    pub storage: Rc<Storage>,
    pub kokoro: Arc<dyn SpeechEngine>,
    pub phonon: Arc<dyn SpeechEngine>,
    pub neutts: Arc<dyn SpeechEngine>,
    pub spawn: Spawner,
    /// Tests keep the sound off.
    pub silent: bool,
}

pub struct ReadAloud {
    storage: Rc<Storage>,
    kokoro: Arc<dyn SpeechEngine>,
    phonon: Arc<dyn SpeechEngine>,
    neutts: Arc<dyn SpeechEngine>,
    /// The voices the user made, oldest first.
    own: Vec<VoiceEntry>,
    spawn: Spawner,
    silent: bool,
    window: AnyWindowHandle,
    events: UnboundedSender<ReadEvent>,
    pub(crate) text: Entity<TextareaState>,
    /// Markdown when the text came from a `.md` file.
    text_format: TextFormat,
    /// What the voice model answered when asked for its voices: an error while it is not
    /// downloaded, or `None` while it is asked.
    voices: Option<Result<Vec<Voice>, SpeechError>>,
    menu: Option<Menu>,
    /// The text of the page.
    read: Deck,
    /// The sample of a voice. It is not kept in History.
    sample: Deck,
    next_job: u64,
    /// The page shows the text to change it, and not the read.
    editing: bool,
    /// Counts the changes of the voice and the speed, so only the last one starts a new voice.
    settle: u64,
    reader: reader::Reader,
    /// Every voice of the model shows, and not the first few.
    all_voices: bool,
    models: Option<Entity<Models>>,
    /// Why the last action failed, in words.
    error: Option<String>,
    /// What the last export or file open did.
    info: Option<String>,
    choosing: bool,
    ticking: bool,
    /// The name of the file the text came from.
    name: Option<String>,
    /// The texts that were read last.
    recents: Vec<Recent>,
    /// The one whose sound is on its way from the disk.
    opening: Option<String>,
    pub(crate) focus: Focus,
}

/// The tab stops of the view, in the order they show.
pub(crate) struct Focus {
    pub open: FocusHandle,
    pub model: FocusHandle,
    pub voice: FocusHandle,
    /// The button that opens the voices the user made.
    pub own: FocusHandle,
    /// The weight slider of the chosen voice, while a blend is on.
    pub weight: FocusHandle,
    /// The voice picker, the weight slider, and the Remove button of each blended voice.
    pub blend: Vec<[FocusHandle; 3]>,
    pub add: FocusHandle,
    pub speed: FocusHandle,
    pub advanced: FocusHandle,
    /// The button of the line that says why the voice model cannot speak.
    pub models: FocusHandle,
    pub preview: FocusHandle,
    pub play: FocusHandle,
    pub export: FocusHandle,
    /// The rows of the open menu.
    pub options: Vec<FocusHandle>,
    pub paste: FocusHandle,
    pub edit: FocusHandle,
    pub back: FocusHandle,
    pub forward: FocusHandle,
    /// The line of the time.
    pub time: FocusHandle,
    pub hint: FocusHandle,
    pub more: FocusHandle,
    /// The download button of each voice model.
    pub downloads: Vec<FocusHandle>,
    /// The listen button and the row of each voice.
    pub voices: Vec<[FocusHandle; 2]>,
    /// The play and the save button of each earlier text.
    pub recents: Vec<[FocusHandle; 2]>,
}

impl EventEmitter<ReadRequest> for ReadAloud {}
impl EventEmitter<ReadFailed> for ReadAloud {}

impl ReadAloud {
    pub fn new(parts: Parts, window: &mut gpui_kit::Window, cx: &mut Context<Self>) -> Self {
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
        let text = cx.new(|cx| TextareaState::new(window, cx));
        let tab = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
        let focus = Focus {
            open: tab(cx),
            model: tab(cx),
            voice: tab(cx),
            own: tab(cx),
            weight: tab(cx),
            blend: (1..MIX_MAX_VOICES)
                .map(|_| [tab(cx), tab(cx), tab(cx)])
                .collect(),
            add: tab(cx),
            speed: tab(cx),
            advanced: tab(cx),
            models: tab(cx),
            preview: tab(cx),
            play: tab(cx),
            export: tab(cx),
            options: Vec::new(),
            paste: tab(cx),
            edit: tab(cx),
            back: tab(cx),
            forward: tab(cx),
            time: tab(cx),
            hint: tab(cx),
            more: tab(cx),
            downloads: VoiceModel::ALL.iter().map(|_| tab(cx)).collect(),
            voices: Vec::new(),
            recents: (0..recent::MOST).map(|_| [tab(cx), tab(cx)]).collect(),
        };
        let own = Library::new(parts.storage.data.voices_dir()).list();
        let mut me = Self {
            storage: parts.storage,
            kokoro: parts.kokoro,
            phonon: parts.phonon,
            neutts: parts.neutts,
            own,
            spawn: parts.spawn,
            silent: parts.silent,
            window: window.window_handle(),
            events,
            text,
            text_format: TextFormat::Plain,
            voices: None,
            menu: None,
            read: Deck::default(),
            sample: Deck::default(),
            next_job: 1,
            editing: true,
            settle: 0,
            reader: reader::Reader::default(),
            all_voices: false,
            models: None,
            error: None,
            info: None,
            choosing: false,
            ticking: false,
            name: None,
            recents: Vec::new(),
            opening: None,
            focus,
        };
        me.load_recents();
        me.load_voices(cx);
        me
    }

    /// The speed as a factor of the voice's normal speed.
    pub fn speed(&self) -> f32 {
        self.storage
            .settings
            .get(SPEED_SETTING)
            .and_then(|value| value.as_f64())
            .map_or(1.0, |speed| speed as f32)
            .clamp(MIN_SPEED, MAX_SPEED)
    }

    pub fn format(&self) -> &'static str {
        "wav"
    }

    /// The voice model that reads.
    pub fn model(&self) -> VoiceModel {
        let key = self.text_setting(MODEL_SETTING);
        VoiceModel::ALL
            .into_iter()
            .find(|model| Some(model.key()) == key.as_deref())
            .unwrap_or(VoiceModel::Kokoro)
    }

    fn engine(&self, model: VoiceModel) -> &Arc<dyn SpeechEngine> {
        match model {
            VoiceModel::Kokoro => &self.kokoro,
            VoiceModel::Phonon => &self.phonon,
            VoiceModel::NeuTts => &self.neutts,
        }
    }

    /// The voices the user made.
    pub fn own_voices(&self) -> &[VoiceEntry] {
        &self.own
    }

    /// Takes the voices the user made after one was added, renamed or deleted. A read with a
    /// deleted voice is over, and the setting lets go of it.
    pub fn set_own_voices(&mut self, own: Vec<VoiceEntry>, cx: &mut Context<Self>) {
        self.own = own;
        if let Some(id) = self.text_setting(NEUTTS_VOICE_SETTING)
            && self.known_neutts_voice(&id).is_none()
            && let Err(error) = self.set(NEUTTS_VOICE_SETTING, json!(""))
        {
            log::warn!("the deleted voice stays in the settings: {error}");
        }
        self.menu = None;
        cx.notify();
    }

    fn known_neutts_voice(&self, id: &str) -> Option<NeuVoice> {
        let own = self.own.iter().find(|voice| voice.id == id);
        own.map(NeuVoice::from)
            .or_else(|| neutts::find_voice(id).map(NeuVoice::from))
    }

    /// The voices NeuTTS offers: the ones the user made, then its own. A Japanese voice needs the
    /// Japanese add-on, so without it none shows.
    pub fn neutts_voices(&self) -> Vec<NeuVoice> {
        let can = |id: &str| match &self.voices {
            Some(Ok(voices)) => voices.iter().any(|voice| voice.id == id),
            _ => true,
        };
        let stock = neutts::VOICES.iter().filter(|voice| can(voice.id));
        self.own
            .iter()
            .map(NeuVoice::from)
            .chain(stock.map(NeuVoice::from))
            .collect()
    }

    /// The chosen NeuTTS voice, or the default one when none is or the one kept is unknown.
    pub fn neutts_voice(&self) -> NeuVoice {
        self.text_setting(NEUTTS_VOICE_SETTING)
            .and_then(|id| self.known_neutts_voice(&id))
            .unwrap_or_else(|| {
                let default = neutts::find_voice(neutts::DEFAULT_VOICE);
                default.unwrap_or(&neutts::VOICES[0]).into()
            })
    }

    /// Asks the window to open the voices the user made.
    pub fn open_voices(&mut self, cx: &mut Context<Self>) {
        cx.emit(ReadRequest::OpenVoices);
    }

    /// The chosen Phonon voice, or the default one when none is or the one kept is unknown.
    pub fn phonon_voice(&self) -> &'static PhononVoice {
        self.text_setting(PHONON_VOICE_SETTING)
            .and_then(|id| phonon::find_voice(&id))
            .or_else(|| phonon::find_voice(phonon::DEFAULT_VOICE))
            .unwrap_or(&phonon::VOICES[0])
    }

    /// The chosen Kokoro voice, or [`DEFAULT_VOICE`] when none is or the one kept is unknown.
    pub fn voice(&self) -> &'static KokoroVoice {
        self.text_setting(VOICE_SETTING)
            .and_then(|id| find_voice(&id))
            .or_else(|| find_voice(DEFAULT_VOICE))
            .unwrap_or(&VOICES[0])
    }

    /// The weight of the chosen voice in a blend.
    pub fn weight(&self) -> u8 {
        self.storage
            .settings
            .get(WEIGHT_SETTING)
            .and_then(|value| value.as_u64())
            .and_then(|weight| u8::try_from(weight).ok())
            .filter(|weight| MIX_WEIGHTS.contains(weight))
            .unwrap_or(DEFAULT_MIX_WEIGHT)
    }

    /// The voices blended into the chosen one, with their weights. Unknown voices, the chosen
    /// voice, a voice twice, and voices past [`MIX_MAX_VOICES`] are left out.
    pub fn blend(&self) -> Vec<(&'static KokoroVoice, u8)> {
        let mut parts: Vec<(&'static KokoroVoice, u8)> = Vec::new();
        let base = self.voice();
        for part in self
            .text_setting(BLEND_SETTING)
            .unwrap_or_default()
            .split('+')
        {
            let Some((id, weight)) = part.split_once(':') else {
                continue;
            };
            let (Some(voice), Ok(weight)) = (find_voice(id), weight.parse::<u8>()) else {
                continue;
            };
            if voice != base
                && MIX_WEIGHTS.contains(&weight)
                && !parts.iter().any(|(known, _)| *known == voice)
                && parts.len() + 1 < MIX_MAX_VOICES
            {
                parts.push((voice, weight));
            }
        }
        parts
    }

    /// The blend Kokoro reads with, or `None` while no voice is blended in.
    pub fn mix(&self) -> Option<VoiceMix> {
        let mut weighted = vec![(self.voice().id, u32::from(self.weight()))];
        weighted.extend(
            self.blend()
                .into_iter()
                .map(|(voice, weight)| (voice.id, u32::from(weight))),
        );
        VoiceMix::new(&weighted)
    }

    /// The voice a read speaks with: the id of the blend, or the chosen voice.
    pub fn spoken_voice(&self) -> String {
        match self.model() {
            VoiceModel::Phonon => self.phonon_voice().id.to_owned(),
            VoiceModel::NeuTts => self.neutts_voice().id,
            VoiceModel::Kokoro => self
                .mix()
                .map_or_else(|| self.voice().id.to_owned(), |mix| mix.id()),
        }
    }

    fn text_setting(&self, key: &str) -> Option<String> {
        self.storage
            .settings
            .get(key)
            .and_then(|value| value.as_str().map(str::to_owned))
            .filter(|text| !text.is_empty())
    }

    /// Why the voice model cannot speak here, in words, or `None` while it can.
    pub fn unavailable(&self) -> Option<String> {
        let name = self.model().name();
        match &self.voices {
            Some(Err(error)) if error.code == SPEECH_UNAVAILABLE && self.updating() => Some(
                format!("The {name} voice model is updating. Progress shows in Models."),
            ),
            Some(Err(error)) if error.code == SPEECH_UNAVAILABLE => Some(format!(
                "The {name} voice model is not downloaded. Download it in Models."
            )),
            Some(Err(_)) => Some("The voices could not be listed. Try again in a moment.".into()),
            _ => None,
        }
    }

    /// The voice model is an earlier version that Models is replacing.
    pub fn updating(&self) -> bool {
        matches!(&self.voices, Some(Err(error))
            if error.code == SPEECH_UNAVAILABLE && error.detail.ends_with(crate::tts_host::UPDATING))
    }

    /// The voice model is not downloaded.
    pub fn needs_model(&self) -> bool {
        matches!(&self.voices, Some(Err(error)) if error.code == SPEECH_UNAVAILABLE)
    }

    /// Asks the voice model again when it could not speak, as after its download in Models.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(self.voices, Some(Err(_))) {
            self.load_voices(cx);
        }
    }

    /// Asks again as soon as one more voice model is ready, so the read-aloud shortcut works
    /// before anyone opens Read aloud, and when an add-on comes or goes, which changes the voices.
    pub fn follow_models(&mut self, models: &Entity<Models>, cx: &mut Context<Self>) {
        self.models = Some(models.clone());
        let mut ready = (0, 0);
        let mut updating = self.storage.voice_models.updating(self.model());
        cx.observe(models, move |me, models, cx| {
            let models = models.read(cx);
            let count = |kind| {
                let (_, rows) = models.of_kind(kind);
                rows.iter()
                    .filter(|row| row.state == ModelState::Ready)
                    .count()
            };
            let now = (count(ModelKind::Voice), count(ModelKind::VoiceExtra));
            // Cancellation and failed migrations can both leave the ready count
            // unchanged. Refresh the cached voice result when the job ends too.
            let active = me.storage.voice_models.updating(me.model());
            if now.1 != ready.1 || active != updating {
                me.load_voices(cx);
            } else if now.0 > ready.0 {
                me.refresh(cx);
            }
            ready = now;
            updating = active;
        })
        .detach();
    }

    pub fn menu(&self) -> Option<Menu> {
        self.menu
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn info(&self) -> Option<&str> {
        self.info.as_deref()
    }

    pub fn choosing(&self) -> bool {
        self.choosing
    }

    /// The parts spoken and the parts in all, while a synthesis runs.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let job = self.read.job.as_ref().or(self.sample.job.as_ref());
        job.map(|job| (job.done, job.total))
    }

    pub fn exporting(&self) -> bool {
        let job = self.read.job.as_ref();
        job.is_some_and(|job| job.export_to.is_some())
    }

    /// True while speech plays or is being made for Play.
    pub fn playing(&self) -> bool {
        self.read.playing() || self.sample.playing()
    }

    /// True from Play until the voice has made the first sound.
    pub fn starting(&self) -> bool {
        self.read.starting() || self.sample.starting()
    }

    /// True while a Preview plays or is being made.
    pub fn previewing(&self) -> bool {
        self.sample.playing()
    }

    /// True while the text itself plays, and not a sample of a voice.
    pub fn reading(&self) -> bool {
        self.read.playing()
    }

    /// True while the user waits for the voice to reach the text.
    pub fn reading_soon(&self) -> bool {
        self.read.starting()
    }

    /// How far the text is read.
    pub fn timeline(&self) -> Timeline {
        self.read.timeline()
    }

    /// The page shows the read and not the field of the text.
    pub fn shows_read(&self) -> bool {
        !self.editing && self.read.audio.is_some()
    }

    /// The sentence the page marks: the one that sounds, or none once the read is over.
    fn marked(&self) -> Option<usize> {
        let time = self.read.timeline();
        let over = self.read.job.is_none() && !self.reading() && time.position >= time.made;
        self.read.sentence().filter(|_| !over)
    }

    /// Tab stops for `count` voices, which the page shows as rows.
    fn voice_stops(&mut self, count: usize, cx: &mut Context<Self>) {
        while self.focus.voices.len() < count {
            let stops = [(); 2].map(|()| cx.focus_handle().tab_stop(true));
            self.focus.voices.push(stops);
        }
    }

    pub fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
        let rows = match menu {
            Menu::Voice | Menu::Blend(_) => VOICES
                .len()
                .max(phonon::VOICES.len())
                .max(self.own.len() + neutts::VOICES.len()),
            Menu::Model => VoiceModel::ALL.len(),
        };
        while self.focus.options.len() < rows {
            self.focus.options.push(cx.focus_handle().tab_stop(true));
        }
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    /// Whether the Advanced rows of Talk back are open.
    pub fn advanced_open(&self) -> bool {
        self.storage.advanced_open("manualRead")
    }

    pub fn toggle_advanced(&mut self, cx: &mut Context<Self>) {
        self.storage.toggle_advanced("manualRead");
        cx.notify();
    }

    /// Chooses the voice model by its key.
    pub fn set_model(&mut self, key: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.set(MODEL_SETTING, json!(key))?;
        self.menu = None;
        self.error = None;
        self.all_voices = false;
        self.load_voices(cx);
        Ok(())
    }

    /// Chooses the voice of the model by its id. A Kokoro voice blended in that becomes the
    /// chosen one leaves the blend.
    pub fn set_voice(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.model() == VoiceModel::Phonon {
            let voice =
                phonon::find_voice(id).ok_or_else(|| format!("Phonon has no voice `{id}`."))?;
            self.set(PHONON_VOICE_SETTING, json!(voice.id))?;
            self.menu = None;
            self.voice_changed(cx);
            return Ok(());
        }
        if self.model() == VoiceModel::NeuTts {
            let voice = self
                .known_neutts_voice(id)
                .ok_or_else(|| format!("NeuTTS has no voice `{id}`."))?;
            self.set(NEUTTS_VOICE_SETTING, json!(voice.id))?;
            self.menu = None;
            self.voice_changed(cx);
            return Ok(());
        }
        let voice = find_voice(id).ok_or_else(|| format!("Kokoro has no voice `{id}`."))?;
        let blend: Vec<_> = self
            .blend()
            .into_iter()
            .filter(|(each, _)| *each != voice)
            .collect();
        self.set(VOICE_SETTING, json!(voice.id))?;
        self.save_blend(&blend)?;
        self.menu = None;
        self.voice_changed(cx);
        Ok(())
    }

    /// Blends one more voice in: the first one not used yet, at the default weight.
    pub fn add_blend_voice(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let mut blend = self.blend();
        if blend.len() + 1 >= MIX_MAX_VOICES {
            return Err(format!("A blend takes up to {MIX_MAX_VOICES} voices."));
        }
        let base = self.voice();
        let Some(next) = VOICES
            .iter()
            .find(|voice| *voice != base && !blend.iter().any(|(each, _)| each == voice))
        else {
            return Err("Every voice is in the blend already.".into());
        };
        blend.push((next, DEFAULT_MIX_WEIGHT));
        self.save_blend(&blend)?;
        self.voice_changed(cx);
        Ok(())
    }

    pub fn remove_blend_voice(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut blend = self.blend();
        if index >= blend.len() {
            return Err(format!("The blend has no voice {}.", index + 1));
        }
        blend.remove(index);
        self.save_blend(&blend)?;
        self.menu = None;
        self.voice_changed(cx);
        Ok(())
    }

    /// Puts the voice `id` at place `index` of the blend.
    pub fn set_blend_voice(
        &mut self,
        index: usize,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let voice = find_voice(id).ok_or_else(|| format!("Kokoro has no voice `{id}`."))?;
        let mut blend = self.blend();
        if index >= blend.len() {
            return Err(format!("The blend has no voice {}.", index + 1));
        }
        let taken = voice == self.voice()
            || blend
                .iter()
                .enumerate()
                .any(|(at, (each, _))| at != index && *each == voice);
        if taken {
            return Err(format!("{} is in the blend already.", voice.name()));
        }
        blend[index].0 = voice;
        self.save_blend(&blend)?;
        self.menu = None;
        self.voice_changed(cx);
        Ok(())
    }

    /// Sets a weight of the blend: the chosen voice's with `None`, else the blended voice at
    /// that place. It snaps to a step of the slider.
    pub fn set_weight(
        &mut self,
        index: Option<usize>,
        weight: f32,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !weight.is_finite() {
            return Err("The weight must be a number.".into());
        }
        let weight = snap_weight(weight);
        match index {
            None => self.set(WEIGHT_SETTING, json!(weight))?,
            Some(index) => {
                let mut blend = self.blend();
                let part = blend
                    .get_mut(index)
                    .ok_or_else(|| format!("The blend has no voice {}.", index + 1))?;
                part.1 = weight;
                self.save_blend(&blend)?;
            }
        }
        self.voice_changed(cx);
        Ok(())
    }

    /// Sets a weight from a place on its slider, from 0 to 1.
    pub fn set_weight_position(
        &mut self,
        index: Option<usize>,
        position: f32,
        cx: &mut Context<Self>,
    ) {
        let (low, high) = (
            f32::from(*MIX_WEIGHTS.start()),
            f32::from(*MIX_WEIGHTS.end()),
        );
        // Every weight of the slider is one the setting takes.
        let _ = self.set_weight(index, low + position.clamp(0.0, 1.0) * (high - low), cx);
    }

    fn save_blend(&self, blend: &[(&KokoroVoice, u8)]) -> Result<(), String> {
        let text: Vec<String> = blend
            .iter()
            .map(|(voice, weight)| format!("{}:{weight}", voice.id))
            .collect();
        self.set(BLEND_SETTING, json!(text.join("+")))
    }

    /// Sets the speed, rounded to a twentieth (1.05, 1.1).
    pub fn set_speed(&mut self, speed: f32, cx: &mut Context<Self>) -> Result<(), String> {
        if !speed.is_finite() {
            return Err("The speed must be a number.".into());
        }
        let twentieths = (f64::from(speed.clamp(MIN_SPEED, MAX_SPEED)) * 20.0).round();
        self.set(SPEED_SETTING, json!(twentieths / 20.0))?;
        self.voice_changed(cx);
        Ok(())
    }

    /// A read that plays goes on with the voice and the speed that are set now, once they rest.
    fn voice_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.settle += 1;
        if !self.read.playing() {
            return;
        }
        let change = self.settle;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |me, cx| {
                if me.settle == change && me.read.playing() {
                    me.go_on(cx);
                }
            });
        })
        .detach();
    }

    /// Plays on from the sentence that was read, in the voice and the speed that are set now.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        // The voice that reads stays while the new model is asked or has no voice.
        if !matches!(self.voices, Some(Ok(_))) {
            return;
        }
        let sentence = self.read.sentence();
        let Some(audio) = &self.read.audio else {
            return;
        };
        let request = Request {
            model: self.model(),
            text: audio.request.text.clone(),
            voice: Some(self.spoken_voice()),
            speed: self.speed(),
        };
        if audio.request == request {
            return;
        }
        let pieces = &audio.pieces;
        let byte = sentence.map_or(0, |at| pieces.sentences[at].start);
        let mut begin = Begin::playing();
        match pieces.time_of(byte) {
            // The sound of an archive has another rate than the voices.
            Some(ms) if ms > 0 && audio.player.samples().0 == SAMPLE_RATE => {
                let (rate, samples) = audio.player.samples();
                let end = (ms * u64::from(rate) / 1000) as usize;
                let samples = samples[..end.min(samples.len())].to_vec();
                let kept = pieces.cut(&request.text, byte, ms);
                begin.kept = Some((samples, kept, byte));
            }
            Some(0) => {}
            _ => begin.jump = Some(byte),
        }
        // An export that waits for the old voice gets the whole text in the new one.
        if let Some(path) = self.read.job.as_mut().and_then(|job| job.export_to.take()) {
            begin.kept = None;
            begin.jump = Some(byte);
            begin.export_to = Some(path);
        }
        // A failure to start shows in the error line.
        let _ = self.start(request, true, begin, cx);
    }

    fn set(&self, key: &str, value: Value) -> Result<(), String> {
        self.storage
            .settings
            .set(key, value)
            .map_err(|error| error.to_string())
    }

    /// Replaces the text, as typing or a file would.
    pub fn set_text(&mut self, text: &str, format: TextFormat, cx: &mut Context<Self>) {
        self.text_format = format;
        self.editing = true;
        (self.name, self.opening) = (None, None);
        self.read.pause();
        let state = self.text.clone();
        let text = text.to_owned();
        // A Wayland reopen replaces the window this view was made in.
        let main = crate::main_window::handle(cx).unwrap_or(self.window);
        let _ = main.update(cx, |_, window, cx| {
            state.update(cx, |state, cx| state.set_value(text, window, cx));
        });
        cx.notify();
    }

    /// Asks the window to open Models, where the voice model downloads.
    pub fn open_models(&mut self, cx: &mut Context<Self>) {
        cx.emit(ReadRequest::OpenModels);
    }

    /// Makes `model` the voice model, and downloads it unless it is on this computer.
    pub fn get(&mut self, model: VoiceModel, cx: &mut Context<Self>) -> Result<(), String> {
        self.set_model(model.key(), cx)?;
        let Some(models) = self.models.clone() else {
            return Ok(());
        };
        let ready = models
            .read(cx)
            .row(model.id())
            .is_some_and(|row| row.state == ModelState::Ready);
        if ready {
            return Ok(());
        }
        models
            .update(cx, |models, cx| models.download(model.id(), cx))
            .or_else(|message| self.refuse(message, cx))
    }

    /// Opens a `.txt` or `.md` file with the picker and puts its text in the text area.
    pub fn choose_text_file(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.choosing {
            return Err("The file picker is already open.".into());
        }
        self.choosing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let paths = crate::import::pick_files(cx).await;
            let _ = this.update(cx, |me, cx| {
                me.choosing = false;
                if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                    me.open_text_file(path, cx);
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// Reads a text file into the text area: Markdown for `.md`, plain text for the rest.
    pub fn open_text_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_text_files(&[path], cx);
    }

    /// Reads text files into the text area, one after the other. One that cannot be read says so,
    /// and the others still open.
    pub fn open_text_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        (self.error, self.info) = (None, None);
        let (mut texts, mut names) = (Vec::new(), Vec::new());
        let mut format = TextFormat::Plain;
        for path in paths {
            match read_text_file(path) {
                Ok(text) => {
                    texts.push(text);
                    names.extend(
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned()),
                    );
                    if TextFormat::of_path(path) == TextFormat::Markdown {
                        format = TextFormat::Markdown;
                    }
                }
                Err(error) => {
                    log::warn!("{error}");
                    self.error = Some(message_of(&error));
                }
            }
        }
        if !texts.is_empty() {
            self.set_text(&texts.join("\n\n"), format, cx);
            self.name = names.pop().filter(|_| names.is_empty());
            hook::record_event("read", "opened");
        }
        cx.notify();
    }

    /// Plays the text from its start: the audio made for it already, or new speech as it is made.
    pub fn play(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let request = match self.request(cx) {
            Ok(request) => request,
            Err(message) => return self.refuse(message, cx),
        };
        self.error = None;
        if !self.audio_fits(&request) {
            return self.start(request, true, Begin::playing(), cx);
        }
        self.sample.clear();
        self.editing = false;
        self.reader.follow = true;
        self.read.seek(0);
        self.read.resume();
        hook::record_event("read", "play");
        self.tick(cx);
        cx.notify();
        Ok(())
    }

    /// The round button of Talk back: stops where it is, or goes on from there.
    pub fn toggle(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.read.playing() {
            self.read.pause();
            hook::record_event("read", "pause");
            cx.notify();
            return Ok(());
        }
        let request = match self.request(cx) {
            Ok(request) => request,
            Err(message) => return self.refuse(message, cx),
        };
        let same_text = |audio: &Audio| audio.request.text == request.text;
        if !self.read.audio.as_ref().is_some_and(same_text) {
            return self.play(cx);
        }
        let time = self.read.timeline();
        let ended = self.read.job.is_none() && time.position >= time.made;
        if ended && !self.audio_fits(&request) {
            return self.play(cx);
        }
        self.error = None;
        self.sample.clear();
        self.editing = false;
        self.reader.follow = true;
        self.read.resume();
        // Starts the voice anew when it changed in between.
        self.go_on(cx);
        hook::record_event("read", "go on");
        self.tick(cx);
        cx.notify();
        Ok(())
    }

    /// Goes `by` milliseconds on, or back.
    pub fn skip(&mut self, by: i64, cx: &mut Context<Self>) {
        let position = self.read.timeline().position;
        self.seek(position.saturating_add_signed(by), cx);
    }

    /// Goes to `ms`, as far as the speech is made.
    pub fn seek(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.read.seek(ms);
        self.reader.follow = true;
        self.tick(cx);
        cx.notify();
    }

    /// Reads from sentence `at` of the text on.
    pub fn read_from(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(audio) = &self.read.audio else {
            return;
        };
        let Some(byte) = audio.pieces.sentences.get(at).map(|each| each.start) else {
            return;
        };
        self.sample.clear();
        self.read.play_from(byte);
        self.go_on(cx);
        self.tick(cx);
        cx.notify();
    }

    /// Goes back from the read to the field of the text. The sound waits where it is.
    pub fn edit(&mut self, cx: &mut Context<Self>) {
        self.read.pause();
        self.editing = true;
        cx.notify();
    }

    /// Takes the text of the clipboard and plays it.
    pub fn paste_and_play(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
            return self.refuse("There is no text to paste. Copy some first.".into(), cx);
        };
        self.set_text(&text, TextFormat::Plain, cx);
        self.play(cx)
    }

    /// Whether every voice of the model shows.
    pub fn all_voices(&self) -> bool {
        self.all_voices
    }

    pub fn toggle_all_voices(&mut self, cx: &mut Context<Self>) {
        self.all_voices = !self.all_voices;
        cx.notify();
    }

    /// Reads [`PREVIEW_TEXT`] with the voice and speed as they are set, or stops the Preview
    /// that plays. A Preview stays out of History.
    pub fn preview(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.previewing() {
            self.stop_sample(cx);
            return Ok(());
        }
        self.play_sample(self.model(), self.spoken_voice(), cx)
    }

    /// Reads a sample with voice `id` of the chosen model, whatever voice is chosen, or stops the
    /// sample that plays.
    pub fn preview_voice(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.previewed_voice() == Some(id) {
            self.stop_sample(cx);
            return Ok(());
        }
        self.play_sample(self.model(), id.to_owned(), cx)
    }

    fn play_sample(
        &mut self,
        model: VoiceModel,
        voice: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if model == self.model()
            && let Some(why) = self.unavailable()
        {
            return self.refuse(why, cx);
        }
        self.error = None;
        // A NeuTTS voice reads every text as its own language.
        let text = match model {
            VoiceModel::NeuTts => self
                .known_neutts_voice(&voice)
                .map_or(PREVIEW_TEXT, |voice| neutts::sample(&voice.language)),
            _ => PREVIEW_TEXT,
        };
        let request = Request {
            model,
            text: text.to_owned(),
            voice: Some(voice),
            speed: self.speed(),
        };
        hook::record_event("read", "preview");
        self.start(request, false, Begin::playing(), cx)
    }

    fn stop_sample(&mut self, cx: &mut Context<Self>) {
        self.sample.clear();
        hook::record_event("read", "stop");
        cx.notify();
    }

    /// The voice a Preview reads with while it plays or is being made.
    pub fn previewed_voice(&self) -> Option<&str> {
        let audio = self.sample.audio.as_ref().filter(|_| self.previewing())?;
        audio.request.voice.as_deref()
    }

    /// Reads a sample with voice `id` that the user made, whatever voice is chosen, or stops the
    /// sample that plays.
    pub fn preview_own(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.previewed_voice() == Some(id) {
            self.stop_sample(cx);
            return Ok(());
        }
        if !self.own.iter().any(|voice| voice.id == id) {
            return self.refuse("This voice is gone.".into(), cx);
        }
        self.play_sample(VoiceModel::NeuTts, id.to_owned(), cx)
    }

    /// Reads with voice `id` that the user made from now on.
    pub fn use_own(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.own.iter().any(|voice| voice.id == id) {
            return Err(format!("There is no voice `{id}`."));
        }
        if self.model() != VoiceModel::NeuTts {
            self.set_model(VoiceModel::NeuTts.key(), cx)?;
        }
        self.set_voice(id, cx)
    }

    /// The voice the user made that reads now.
    pub fn used_own(&self) -> Option<String> {
        let id = (self.model() == VoiceModel::NeuTts).then(|| self.neutts_voice().id)?;
        self.own.iter().any(|voice| voice.id == id).then_some(id)
    }

    /// Stops the sound and any speech still being made. Audio that is complete stays for the
    /// next Play or an export.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.sample.clear();
        // An export goes on; only the sound stops.
        if self.read.job.is_some() && !self.exporting() {
            self.read.clear();
        }
        self.read.pause();
        hook::record_event("read", "stop");
        cx.notify();
    }

    /// Asks where to save the audio, then writes it: at once when the audio of this text is
    /// complete, else once it is made.
    pub fn export(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.exporting() || self.choosing {
            return self.refuse("An export is already running.".into(), cx);
        }
        let request = match self.request(cx) {
            Ok(request) => request,
            Err(message) => return self.refuse(message, cx),
        };
        self.error = None;
        self.info = None;
        self.choosing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let chosen = save_dialog::choose(
                cx,
                "Export audio",
                default_directory(),
                "Read aloud.wav".into(),
            )
            .await;
            let _ = this.update(cx, |me, cx| {
                me.choosing = false;
                match chosen {
                    Ok(Some(path)) => me.export_to(request, path.with_extension("wav"), cx),
                    Ok(None) => {}
                    Err(message) => me.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    fn export_to(&mut self, request: Request, path: PathBuf, cx: &mut Context<Self>) {
        let whole = |audio: &Audio| audio.request == request && !audio.mixed;
        if !self.read.audio.as_ref().is_some_and(whole) {
            // The whole text in one voice. A read of the same text goes on where it is.
            let begin = Begin {
                play: self.read.playing(),
                export_to: Some(path),
                kept: None,
                jump: self.place_in(&request),
            };
            // That read went in History when it ended.
            let known = begin.jump.is_some()
                && self.read.audio.as_ref().is_some_and(|audio| audio.complete);
            let row = self.read.audio.as_ref().and_then(|audio| audio.row.clone());
            // A failure to start shows in the error line.
            if self.start(request, true, begin, cx).is_ok()
                && let Some(audio) = &mut self.read.audio
            {
                audio.in_history = known;
                audio.row = row.filter(|_| known);
            }
        } else if let Some(job) = &mut self.read.job {
            job.export_to = Some(path);
        } else {
            self.write(path);
        }
    }

    /// The word the read of the same text is at.
    fn place_in(&self, request: &Request) -> Option<usize> {
        let audio = self.read.audio.as_ref()?;
        let sentence = self.read.sentence()?;
        (audio.request.text == request.text).then(|| audio.pieces.sentences[sentence].start)
    }

    fn refuse(&mut self, message: String, cx: &mut Context<Self>) -> Result<(), String> {
        self.error = Some(message.clone());
        hook::record_event("read", "refused");
        cx.notify();
        Err(message)
    }

    /// The audio of `request` exists, complete or on its way.
    fn audio_fits(&self, request: &Request) -> bool {
        let audio = self.read.audio.as_ref();
        audio.is_some_and(|audio| &audio.request == request)
    }

    /// What Play or Export would speak now.
    fn request(&self, cx: &App) -> Result<Request, String> {
        if let Some(why) = self.unavailable() {
            return Err(why);
        }
        let raw = self.text.read(cx).value().to_string();
        let text = prepare(&raw, self.text_format).map_err(|error| message_of(&error))?;
        Ok(Request {
            model: self.model(),
            text,
            voice: Some(self.spoken_voice()),
            speed: self.speed(),
        })
    }

    /// Starts a new synthesis; the old one stops. `keep` is for the text, which goes in History once
    /// it is spoken to the end. Anything else is a sample of a voice.
    fn start(
        &mut self,
        request: Request,
        keep: bool,
        begin: Begin,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.sample.clear();
        if keep {
            self.opening = None;
            self.keep_place();
            self.read.halt();
        } else {
            self.read.pause();
        }
        let mixed = begin.kept.is_some();
        let (kept, pieces, from) = match begin.kept {
            Some(kept) => kept,
            None => (Vec::new(), Pieces::of(&request.text), 0),
        };
        let player = match Player::from_samples(SAMPLE_RATE, kept) {
            Ok(player) if self.silent => player.silenced(),
            Ok(player) => player,
            Err(error) => return self.refuse(format!("The sound could not start: {error}"), cx),
        };
        let id = self.next_job;
        self.next_job += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let engine = Arc::clone(self.engine(request.model));
        let text = request.text[from..].to_owned();
        let (voice, speed) = (request.voice.clone(), request.speed);
        let (flag, events) = (Arc::clone(&stop), self.events.clone());
        let spawned = (self.spawn)(Box::new(move || {
            let synthesis = synthesize(engine, text, voice, speed);
            loop {
                match synthesis.events().recv_timeout(STOP_POLL) {
                    Ok(event) => {
                        let last = !matches!(event, SpeechEvent::Audio { .. });
                        if events
                            .unbounded_send(ReadEvent::Speech { job: id, event })
                            .is_err()
                            || last
                        {
                            return;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) if flag.load(Ordering::Relaxed) => {
                        synthesis.cancel();
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }));
        if let Err(error) = spawned {
            return self.refuse(format!("Read aloud could not start: {error}"), cx);
        }
        hook::record_event(
            "read",
            if begin.play {
                "speak play"
            } else {
                "speak export"
            },
        );
        let (voice_name, language) = match request.voice.as_deref() {
            Some(id) if request.model == VoiceModel::NeuTts => {
                let voice = self.known_neutts_voice(id);
                voice.map_or_else(|| (id.to_owned(), None), |v| (v.name, Some(v.language)))
            }
            voice => voice_facts(voice),
        };
        let kept = pieces.spoken();
        let deck = Deck {
            audio: Some(Audio {
                request,
                player,
                pieces,
                complete: false,
                voice_name,
                language,
                mixed,
                in_history: false,
                row: None,
                kept_at: None,
                name: self.name.clone(),
            }),
            job: Some(Job {
                id,
                stop,
                done: kept,
                total: 0,
                kept,
                play: begin.play,
                jump: begin.jump,
                export_to: begin.export_to,
            }),
        };
        if keep {
            self.editing = !begin.play && self.editing;
            self.reader.follow |= !mixed;
            self.read = deck;
            // The sound goes on behind the part that is kept.
            // Only the player moves: `Deck::seek` forgets the word the job goes to.
            if let Some(audio) = &mut self.read.audio {
                audio.player.seek_ms(audio.player.duration_ms());
            }
        } else {
            self.sample = deck;
        }
        self.tick(cx);
        cx.notify();
        Ok(())
    }

    /// Repaints a few times a second while sound plays, so the buttons follow the end.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PLAYING_TICK).await;
                let going = this.update(cx, |me, cx| {
                    cx.notify();
                    me.keep_place();
                    me.ticking = me.playing() || me.read.job.is_some();
                    me.ticking
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Asks the voice model whether it can speak.
    fn load_voices(&mut self, cx: &mut Context<Self>) {
        self.voices = None;
        let model = self.model();
        let speech = Arc::clone(self.engine(model));
        let events = self.events.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let _ = events.unbounded_send(ReadEvent::Voices(model, speech.voices()));
        }));
        if let Err(error) = spawned {
            self.voices = Some(Err(SpeechError::failed(error.to_string())));
        }
        cx.notify();
    }

    fn handle(&mut self, event: ReadEvent, cx: &mut Context<Self>) {
        match event {
            ReadEvent::Voices(model, voices) => {
                if let Err(error) = &voices {
                    log::info!("{error}");
                }
                // The answer of a model that is no longer the chosen one says nothing.
                if model == self.model() {
                    self.voices = Some(voices);
                    self.voice_changed(cx);
                }
            }
            ReadEvent::Speech { job, event } => {
                let runs = |deck: &Deck| deck.job.as_ref().is_some_and(|running| running.id == job);
                if runs(&self.read) {
                    self.speech(event, true, cx);
                } else if runs(&self.sample) {
                    self.speech(event, false, cx);
                }
            }
            ReadEvent::Exported { path, result } => self.exported(&path, result),
            ReadEvent::Kept { row, file, written } => self.save_read(*row, &file, written, cx),
            ReadEvent::Opened(opened) => self.opened(*opened, cx),
        }
        cx.notify();
    }

    /// Takes what a synthesis says: of the text of the page with `keep`, else of a sample.
    fn speech(&mut self, event: SpeechEvent, keep: bool, cx: &mut Context<Self>) {
        let deck = if keep {
            &mut self.read
        } else {
            &mut self.sample
        };
        match event {
            SpeechEvent::Audio {
                samples,
                done,
                total,
            } => deck.append(&samples, done, total),
            SpeechEvent::Done => {
                hook::record_event("read", "spoken");
                let job = deck.finish();
                if !keep {
                    return;
                }
                if let Some(path) = job.and_then(|job| job.export_to) {
                    self.write(path);
                }
                self.keep_in_history(cx);
            }
            SpeechEvent::Cancelled => deck.clear(),
            SpeechEvent::Failed(error) => {
                log::warn!("{error}");
                let message = message_of(&error);
                deck.clear();
                self.error = Some(message.clone());
                hook::record_event("read", &format!("failed {}", error.code));
                cx.emit(ReadFailed(message));
            }
        }
    }

    /// Puts the read in History: the text, the engine, the voice, and the audio while the
    /// retention setting keeps the audio of a finished dictation.
    fn keep_in_history(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        let Some(audio) = &mut self.read.audio else {
            return;
        };
        if audio.player.duration_ms() == 0 || audio.in_history {
            return;
        }
        let storage = &self.storage;
        let created_at = history::now_ms();
        let id = history::new_id(u64::try_from(created_at).unwrap_or(0));
        audio.row = Some(id.clone());
        let keep = crate::controller::retention_of(&storage.settings).keeps("completed");
        let folder = storage.data.audio_dir();
        let file = folder.join(format!("{id}.wav"));
        let request = &audio.request;
        let row = Row {
            id: id.clone(),
            created_at,
            kind: "read".to_owned(),
            status: "completed".to_owned(),
            duration_ms: i64::try_from(audio.player.duration_ms()).unwrap_or(i64::MAX),
            model_id: Some(request.model.key().to_owned()),
            language_requested: audio.language.clone(),
            final_text: Some(request.text.clone()),
            insert_outcome: Some("none".to_owned()),
            source_name: Some(audio.voice_name.clone()),
            audio_removed_at: (!keep).then_some(created_at),
            facts: Some(Facts {
                read: place,
                ..Facts::default()
            }),
            ..Row::default()
        };
        if !keep {
            self.save_read(row, &file, false, cx);
            return;
        }
        // The row goes in once the file is on disk, so it never names audio that is not there.
        let (rate, samples) = audio.player.samples();
        let events = self.events.clone();
        let (job_row, job_file) = (Box::new(row.clone()), file.clone());
        let spawned = (self.spawn)(Box::new(move || {
            let written = write_kept(rate, &samples, &folder, &job_file);
            let _ = events.unbounded_send(ReadEvent::Kept {
                row: job_row,
                file: job_file,
                written,
            });
        }));
        if let Err(error) = spawned {
            log::warn!("the audio of a read aloud was not kept: {error}");
            self.save_read(row, &file, false, cx);
        }
    }

    /// Saves the History row of a read; `written` says its audio is at `file`.
    fn save_read(&mut self, mut row: Row, file: &Path, written: bool, cx: &mut Context<Self>) {
        if written {
            row.audio_path = Some(format!("audio/{}.wav", row.id));
        }
        if let Err(error) = history::save(&self.storage.database, &row, &[]) {
            log::error!("{HISTORY_WRITE_FAILED} the history row of a read was not saved: {error}");
            hook::record_event("history", &format!("write-failed {HISTORY_WRITE_FAILED}"));
            if written && let Err(error) = fs::remove_file(file) {
                log::warn!("the audio of an unsaved read was not removed: {error}");
            }
            return;
        }
        hook::record_event("history", "saved read");
        // The sound went on while the row was on its way.
        if let Some(audio) = &mut self.read.audio {
            audio.kept_at = None;
        }
        self.keep_place();
        self.load_recents();
        cx.emit(ReadRequest::Saved);
    }

    /// Writes the audio to `path` on a thread of its own. The status row says what happened
    /// once the file is done.
    fn write(&mut self, path: PathBuf) {
        let Some(audio) = &self.read.audio else {
            return;
        };
        let (rate, samples) = audio.player.samples();
        let events = self.events.clone();
        let target = path.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let result = hushpen_audio::write_wav(&target, rate, &samples)
                .map_err(|error| error.to_string());
            let _ = events.unbounded_send(ReadEvent::Exported {
                path: target,
                result,
            });
        }));
        if let Err(error) = spawned {
            self.exported(&path, Err(error.to_string()));
        }
    }

    fn exported(&mut self, path: &Path, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.info = Some(format!("Saved the audio to {}.", shown_path(path)));
                hook::record_event("read", &format!("exported {}", path.display()));
            }
            Err(error) => {
                log::warn!("the read aloud audio was not written: {error}");
                self.error = Some(format!(
                    "The audio could not be saved to {}: {error}",
                    shown_path(path)
                ));
            }
        }
    }

    pub fn state_json(&self, cx: &App) -> Value {
        let audio = self.sample.audio.as_ref().or(self.read.audio.as_ref());
        let (voice, voice_name, voices): (String, String, Vec<Value>) = match self.model() {
            VoiceModel::Phonon => (
                self.phonon_voice().id.to_owned(),
                self.phonon_voice().name.to_owned(),
                phonon::VOICES
                    .iter()
                    .map(|voice| json!({"id": voice.id, "name": voice.name, "group": voice.group}))
                    .collect(),
            ),
            VoiceModel::NeuTts => {
                let chosen = self.neutts_voice();
                let voices = self.neutts_voices();
                (
                    chosen.id,
                    chosen.name,
                    voices
                        .iter()
                        .map(|voice| {
                            json!({"id": voice.id, "name": voice.name, "group": voice.group})
                        })
                        .collect(),
                )
            }
            VoiceModel::Kokoro => (
                self.voice().id.to_owned(),
                self.voice().name(),
                VOICES
                    .iter()
                    .map(|voice| {
                        json!({"id": voice.id, "name": voice.name(), "group": voice.group()})
                    })
                    .collect(),
            ),
        };
        json!({
            "model": self.model().key(),
            "voice": voice,
            "voice_name": voice_name,
            "weight": self.weight(),
            "blend": self.blend().iter().map(|(voice, weight)| json!({
                "id": voice.id,
                "weight": weight,
            })).collect::<Vec<_>>(),
            "spoken_voice": self.spoken_voice(),
            "voices": voices,
            "speed": self.speed(),
            "format": self.format(),
            "loading": self.voices.is_none(),
            "unavailable": self.unavailable(),
            "needs_model": self.needs_model(),
            "text_chars": self.text.read(cx).value().chars().count(),
            "playing": self.playing(),
            "starting": self.starting(),
            "previewing": self.previewing(),
            "exporting": self.exporting(),
            "choosing": self.choosing,
            "progress": self.progress().map(|(done, total)| json!({"done": done, "total": total})),
            "audio_ms": audio.map(|audio| audio.player.duration_ms()),
            "complete": audio.is_some_and(|audio| audio.complete),
            "reading": self.reading(),
            "editing": !self.shows_read(),
            "position_ms": self.timeline().position,
            "total_ms": self.timeline().total,
            "sentence": self.read.sentence(),
            "recents": self.recents.iter().map(Recent::json).collect::<Vec<_>>(),
            "error": self.error,
            "info": self.info,
        })
    }
}

/// The name of a voice or a blend and the language it speaks, for History: `Heart`, or
/// `Heart 50%, Adam 30%, Emma 20%`.
fn voice_facts(voice: Option<&str>) -> (String, Option<String>) {
    if let Some(mix) = voice.and_then(VoiceMix::parse) {
        let names: Vec<String> = mix
            .parts
            .iter()
            .map(|(voice, share)| format!("{} {share}%", voice.name()))
            .collect();
        return (names.join(", "), Some(primary(mix.parts[0].0.language())));
    }
    if let Some(found) = voice.and_then(phonon::find_voice) {
        return (found.name.to_owned(), Some(primary(found.language())));
    }
    voice
        .and_then(find_voice)
        .or_else(|| find_voice(DEFAULT_VOICE))
        .map_or_else(
            || (voice.unwrap_or_default().to_owned(), None),
            |found| (found.name(), Some(primary(found.language()))),
        )
}

/// Writes the audio History keeps of a read; `false` when it could not be written.
fn write_kept(rate: u32, samples: &[f32], folder: &Path, file: &Path) -> bool {
    let written = fs::create_dir_all(folder)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            hushpen_audio::write_wav(file, rate, samples).map_err(|error| error.to_string())
        });
    if let Err(error) = &written {
        log::warn!("the audio of a read aloud was not kept: {error}");
    }
    written.is_ok()
}

/// `weight` as one the weight sliders offer: the nearest step within [`MIX_WEIGHTS`].
fn snap_weight(weight: f32) -> u8 {
    let steps = (weight / f32::from(WEIGHT_STEP)).round().clamp(0.0, 255.0) as u8;
    steps
        .saturating_mul(WEIGHT_STEP)
        .clamp(*MIX_WEIGHTS.start(), *MIX_WEIGHTS.end())
}

/// Where `weight` stands on a weight slider, from 0 to 1.
pub fn weight_position(weight: u8) -> f32 {
    let (low, high) = (*MIX_WEIGHTS.start(), *MIX_WEIGHTS.end());
    f32::from(weight.clamp(low, high) - low) / f32::from(high - low)
}

/// `en` for `en-US`, `en_GB`, or `en`.
fn primary(tag: &str) -> String {
    tag.split(['-', '_'])
        .next()
        .unwrap_or(tag)
        .to_ascii_lowercase()
}

/// The English name of a language, or its code when Hushpen has no name for it.
pub fn language_name(code: &str) -> String {
    hushpen_core::language::name(code).map_or_else(|| code.to_owned(), str::to_owned)
}

/// What the view says for a failure. The code and the detail stay in the log.
fn message_of(error: &SpeechError) -> String {
    match error.code {
        SPEECH_NO_TEXT => "There is no text to read. Type some, or open a text file.".to_owned(),
        SPEECH_TEXT_TOO_LONG => "The text is too long. Read aloud takes up to 1 MB.".to_owned(),
        SPEECH_TEXT_UNREADABLE => "That file could not be read as text.".to_owned(),
        SPEECH_VOICE_MISSING => "That voice is not in the model. Choose another voice.".to_owned(),
        SPEECH_UNAVAILABLE => {
            "The voice model is not downloaded. Download it in Models.".to_owned()
        }
        _ => "The voice stopped while reading. Try again.".to_owned(),
    }
}

#[cfg(test)]
mod tests;
