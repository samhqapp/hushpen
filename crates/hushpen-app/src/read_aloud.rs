//! Read aloud: typed text, a `.txt` or `.md` file, or the selection the read-aloud shortcut
//! takes, spoken by Kokoro, Phonon or NeuTTS. The audio plays while the rest is still being
//! spoken, and it exports as a WAV. The voice, the voices blended into it with their weights, the speed, and the format
//! the user picks are kept in settings. Each text of the Manual view that is spoken to the end
//! goes in History as a row of kind `read`, with its audio while the audio retention keeps it.

pub mod panel;

use crate::history::export::{default_directory, shown_path};
use crate::history::save_dialog;
use crate::hook;
use crate::models::{Models, Spawner};
use crate::storage::Storage;
use crate::tts_host::VoiceModel;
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
use hushpen_store::history::{self, Row};
use hushpen_store::voices::{Library, VoiceEntry};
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

/// The speech made for one request so far. The player holds the samples.
struct Audio {
    request: Request,
    player: Player,
    complete: bool,
    /// The name of the voice and the language it speaks, such as `en`, for the History row.
    voice_name: String,
    language: Option<String>,
    /// A Preview is not kept in History.
    keep: bool,
}

/// A synthesis on its way.
struct Job {
    id: u64,
    stop: Arc<AtomicBool>,
    done: usize,
    total: usize,
    /// Play the audio as it arrives.
    play: bool,
    /// Write the audio here once it is complete.
    export_to: Option<PathBuf>,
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
    job: Option<Job>,
    next_job: u64,
    audio: Option<Audio>,
    /// Why the last action failed, in words.
    error: Option<String>,
    /// What the last export or file open did.
    info: Option<String>,
    choosing: bool,
    ticking: bool,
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
        let text = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("Type or paste the text to read aloud")
        });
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
            job: None,
            next_job: 1,
            audio: None,
            error: None,
            info: None,
            choosing: false,
            ticking: false,
            focus,
        };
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
        self.job.as_ref().map(|job| (job.done, job.total))
    }

    pub fn exporting(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.export_to.is_some())
    }

    /// True while speech plays or is being made for Play.
    pub fn playing(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.play)
            || self
                .audio
                .as_ref()
                .is_some_and(|audio| audio.player.is_playing())
    }

    /// True from Play until the voice has made the first sound.
    pub fn starting(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.play)
            && self
                .audio
                .as_ref()
                .is_some_and(|audio| audio.player.duration_ms() == 0)
    }

    /// True while a Preview plays or is being made.
    pub fn previewing(&self) -> bool {
        self.playing() && self.audio.as_ref().is_some_and(|audio| !audio.keep)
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

    /// Whether the Advanced rows of the Manual view are open.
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
            cx.notify();
            return Ok(());
        }
        if self.model() == VoiceModel::NeuTts {
            let voice = self
                .known_neutts_voice(id)
                .ok_or_else(|| format!("NeuTTS has no voice `{id}`."))?;
            self.set(NEUTTS_VOICE_SETTING, json!(voice.id))?;
            self.menu = None;
            cx.notify();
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
        cx.notify();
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
        cx.notify();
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
        cx.notify();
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
        cx.notify();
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
        cx.notify();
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
        cx.notify();
        Ok(())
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
        match read_text_file(&path) {
            Ok(text) => {
                self.error = None;
                self.info = None;
                self.set_text(&text, TextFormat::of_path(&path), cx);
                hook::record_event("read", "opened");
            }
            Err(error) => {
                log::warn!("{error}");
                self.error = Some(message_of(&error));
            }
        }
        cx.notify();
    }

    /// Plays the text: the audio made for it already, or new speech as it is made.
    pub fn play(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let request = match self.request(cx) {
            Ok(request) => request,
            Err(message) => return self.refuse(message, cx),
        };
        self.error = None;
        if !self.audio_fits(&request) {
            return self.start(request, true, None, true, cx);
        }
        if let Some(job) = &mut self.job {
            job.play = true;
        }
        if let Some(audio) = &mut self.audio
            && audio.player.duration_ms() > 0
        {
            audio.player.seek_ms(0);
            audio.player.play();
        }
        hook::record_event("read", "play");
        self.tick(cx);
        cx.notify();
        Ok(())
    }

    /// Reads [`PREVIEW_TEXT`] with the voice and speed as they are set, or stops the Preview
    /// that plays. A Preview stays out of History.
    pub fn preview(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.previewing() {
            self.stop(cx);
            return Ok(());
        }
        if let Some(why) = self.unavailable() {
            return self.refuse(why, cx);
        }
        self.error = None;
        // A NeuTTS voice reads every text as its own language.
        let text = match self.model() {
            VoiceModel::NeuTts => neutts::sample(&self.neutts_voice().language),
            _ => PREVIEW_TEXT,
        };
        let request = Request {
            model: self.model(),
            text: text.to_owned(),
            voice: Some(self.spoken_voice()),
            speed: self.speed(),
        };
        hook::record_event("read", "preview");
        self.start(request, true, None, false, cx)
    }

    /// The voice a Preview reads with while it plays or is being made.
    pub fn previewed_voice(&self) -> Option<&str> {
        let audio = self.audio.as_ref().filter(|_| self.previewing())?;
        audio.request.voice.as_deref()
    }

    /// Reads a sample with voice `id` that the user made, whatever voice is chosen, or stops the
    /// sample that plays.
    pub fn preview_own(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.previewed_voice() == Some(id) {
            self.stop(cx);
            return Ok(());
        }
        let Some(voice) = self.own.iter().find(|voice| voice.id == id) else {
            return self.refuse("This voice is gone.".into(), cx);
        };
        let request = Request {
            model: VoiceModel::NeuTts,
            text: neutts::sample(&voice.reference.language).to_owned(),
            voice: Some(id.to_owned()),
            speed: self.speed(),
        };
        self.error = None;
        hook::record_event("read", "preview");
        self.start(request, true, None, false, cx)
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
        match self.job.take() {
            // The export goes on; only the sound stops.
            Some(job) if job.export_to.is_some() => self.job = Some(Job { play: false, ..job }),
            Some(job) => {
                job.stop.store(true, Ordering::Relaxed);
                self.audio = None;
            }
            None => {}
        }
        if let Some(audio) = &mut self.audio {
            audio.player.pause();
        }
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
        if self.audio_fits(&request) && self.audio.as_ref().is_some_and(|audio| audio.complete) {
            self.write(path);
            return;
        }
        match &mut self.job {
            Some(job)
                if self
                    .audio
                    .as_ref()
                    .is_some_and(|audio| audio.request == request) =>
            {
                job.export_to = Some(path);
            }
            // A failure to start shows in the error line.
            _ => {
                let _ = self.start(request, false, Some(path), true, cx);
            }
        }
    }

    fn refuse(&mut self, message: String, cx: &mut Context<Self>) -> Result<(), String> {
        self.error = Some(message.clone());
        hook::record_event("read", "refused");
        cx.notify();
        Err(message)
    }

    /// The audio of `request` exists, complete or on its way.
    fn audio_fits(&self, request: &Request) -> bool {
        self.audio
            .as_ref()
            .is_some_and(|audio| audio.keep && &audio.request == request)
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

    /// Starts a new synthesis; the old one stops. `keep` puts the read in History once it is
    /// spoken to the end.
    fn start(
        &mut self,
        request: Request,
        play: bool,
        export_to: Option<PathBuf>,
        keep: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(old) = self.job.take() {
            old.stop.store(true, Ordering::Relaxed);
        }
        let player = match Player::from_samples(SAMPLE_RATE, Vec::new()) {
            Ok(player) if self.silent => player.silenced(),
            Ok(player) => player,
            Err(error) => return self.refuse(format!("The sound could not start: {error}"), cx),
        };
        let id = self.next_job;
        self.next_job += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let engine = Arc::clone(self.engine(request.model));
        let (text, voice, speed) = (request.text.clone(), request.voice.clone(), request.speed);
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
        hook::record_event("read", if play { "speak play" } else { "speak export" });
        let (voice_name, language) = match request.voice.as_deref() {
            Some(id) if request.model == VoiceModel::NeuTts => {
                let voice = self.known_neutts_voice(id);
                voice.map_or_else(|| (id.to_owned(), None), |v| (v.name, Some(v.language)))
            }
            voice => voice_facts(voice),
        };
        self.audio = Some(Audio {
            request,
            player,
            complete: false,
            voice_name,
            language,
            keep,
        });
        self.job = Some(Job {
            id,
            stop,
            done: 0,
            total: 0,
            play,
            export_to,
        });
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
                    me.ticking = me.playing() || me.job.is_some();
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
                }
            }
            ReadEvent::Speech { job, event } => {
                if self.job.as_ref().is_some_and(|running| running.id == job) {
                    self.speech(event, cx);
                }
            }
            ReadEvent::Exported { path, result } => self.exported(&path, result),
            ReadEvent::Kept { row, file, written } => self.save_read(*row, &file, written, cx),
        }
        cx.notify();
    }

    fn speech(&mut self, event: SpeechEvent, cx: &mut Context<Self>) {
        let (Some(job), Some(audio)) = (&mut self.job, &mut self.audio) else {
            return;
        };
        match event {
            SpeechEvent::Audio {
                samples,
                done,
                total,
            } => {
                audio.player.append(&samples);
                (job.done, job.total) = (done, total);
                if job.play && !audio.player.is_playing() {
                    audio.player.play();
                }
            }
            SpeechEvent::Done => {
                audio.complete = true;
                hook::record_event("read", "spoken");
                let export = job.export_to.take();
                let keep = audio.keep;
                self.job = None;
                if let Some(path) = export {
                    self.write(path);
                }
                if keep {
                    self.keep_in_history(cx);
                }
            }
            SpeechEvent::Cancelled => {
                self.job = None;
                self.audio = None;
            }
            SpeechEvent::Failed(error) => {
                log::warn!("{error}");
                let message = message_of(&error);
                self.error = Some(message.clone());
                self.job = None;
                self.audio = None;
                hook::record_event("read", &format!("failed {}", error.code));
                cx.emit(ReadFailed(message));
            }
        }
    }

    /// Puts the read in History: the text, the engine, the voice, and the audio while the
    /// retention setting keeps the audio of a finished dictation.
    fn keep_in_history(&mut self, cx: &mut Context<Self>) {
        let Some(audio) = &self.audio else {
            return;
        };
        if audio.player.duration_ms() == 0 {
            return;
        }
        let storage = &self.storage;
        let created_at = history::now_ms();
        let id = history::new_id(u64::try_from(created_at).unwrap_or(0));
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
        cx.emit(ReadRequest::Saved);
    }

    /// Writes the audio to `path` on a thread of its own. The status row says what happened
    /// once the file is done.
    fn write(&mut self, path: PathBuf) {
        let Some(audio) = &self.audio else {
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
            "audio_ms": self.audio.as_ref().map(|audio| audio.player.duration_ms()),
            "complete": self.audio.as_ref().is_some_and(|audio| audio.complete),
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
