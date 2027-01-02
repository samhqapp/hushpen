//! What the main window shows in a Light or Dark baseline: the shell, Home, the onboarding
//! steps, and every view with the panels the app attaches and a fixed set of data.

use crate::scan::{Node, Rect};
use crate::{OneMicrophone, Revoked, headless_in, pixel_data_dir};
use gpui_kit::base::test_support::snapshots;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Entity, ExternalPaths, FileDropEvent, HeadlessAppContext, InputEvent as _,
    ScrollDelta, SharedString, point, px, size,
};
use hushpen_app::about::{About, Build, SystemOpener};
use hushpen_app::agents::{Recent, SkillState, TestResult};
use hushpen_app::agents_page::{self, AgentsPage, Part};
use hushpen_app::controller::{Controller, Engine, KeysStatus, monotonic_clock, monotonic_ms};
use hushpen_app::devices::{AddMethod, Devices};
use hushpen_app::dictation::Dictation;
use hushpen_app::dictionary::Dictionary;
use hushpen_app::enhance::{Parts as EnhanceParts, Tuning};
use hushpen_app::files::Files;
use hushpen_app::history::History;
use hushpen_app::import::{Import, ImportRunner, Parts as ImportParts};
use hushpen_app::meetings::{Meetings, Parts as MeetingParts};
use hushpen_app::mic::Mic;
use hushpen_app::models::{self, Models};
use hushpen_app::net::endpoint::UreqTransport;
use hushpen_app::net::update::CheckError;
use hushpen_app::notes::Notes;
use hushpen_app::onboarding::{Guide, Onboarding, Parts as OnboardingParts};
use hushpen_app::read_aloud::{Parts as ReadParts, ReadAloud};
use hushpen_app::settings::endpoint::EndpointForm;
use hushpen_app::settings::{Parts as SettingsParts, Settings, SettingsPage};
use hushpen_app::shell::Shell;
use hushpen_app::shortcuts::{KeyControl, Shortcuts};
use hushpen_app::storage::{self, Storage};
use hushpen_app::theme::{Appearance, space};
use hushpen_app::updater::{Checker, Parts as UpdaterParts, SystemInstaller, Updater, wall_clock};
use hushpen_app::voices::{Parts as VoiceParts, VoiceLibrary};
use hushpen_audio::voice_clip::Clip;
use hushpen_core::error::ENGINE_BAD_AUDIO;
use hushpen_core::neutts;
use hushpen_core::notes::{Kind, structure};
use hushpen_core::onboarding::{Session, Step};
use hushpen_core::os::Os;
use hushpen_core::remote::manage::{
    HostGpu, HostStatus, InMemory, MemoryState, Networks, RunOn, ShareStatus,
};
use hushpen_core::remote::{Device, Health, ONLINE, Probe, Serves, UnloadRule, remote_hosts};
use hushpen_core::shortcut::{Bindings, Combo, Conflict, Platform};
use hushpen_core::update::{Offer, Version};
use hushpen_engine::{
    Failure, ImportProgress, JobOutcome, Segment as EngineSegment, Transcription,
};
use hushpen_speech::{Pcm, SpeechEngine, SpeechError, Voice, VoiceQuality};
use hushpen_store::data_dir::DataDir;
use hushpen_store::history::{self, Row};
use hushpen_store::settings::{RemoteDevice, RemoteSettings, Routes, Transport};
use hushpen_store::voices::Library;
use hushpen_store::{meeting, note};
use image::RgbaImage;
use serde_json::json;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// A key listener that holds nothing and hears nothing, so the shortcut fields can open.
struct QuietKeys;

struct QuietGuide;

impl Guide for QuietGuide {
    fn request(
        &self,
        _: hushpen_core::permission::Permission,
        _: bool,
    ) -> Option<futures::channel::oneshot::Receiver<()>> {
        None
    }

    fn open(&self, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn relaunch(&self) -> Result<(), String> {
        Ok(())
    }
}

/// The feed of every scene: this version is the newest. The Updates view of a fresh folder never
/// asks, because the check is off; Check for Updates in About asks once.
struct NoFeed;

impl Checker for NoFeed {
    fn check(&self, _: &Version) -> Result<Offer, CheckError> {
        Ok(Offer::UpToDate)
    }
}

impl KeyControl for QuietKeys {
    fn set_bindings(&self, _: Bindings) {}

    fn start_recording(&self) {}

    fn stop_recording(&self) {}

    fn conflict(&self, _: &Combo) -> Option<Conflict> {
        None
    }
}

/// One capture and the elements the same frame registered for the hook.
pub struct Shot {
    pub image: RgbaImage,
    pub nodes: Vec<Node>,
}

/// What a Light and Dark baseline shows.
#[derive(Debug, Clone, Copy)]
pub enum Scene {
    /// The shell with its sidebar and title bar around a placeholder view.
    Shell,
    /// Home with about eight months of seeded dictations and the default speech model.
    Home,
    HomeRecent,
    /// Home on first run: no history and no speech model.
    HomeEmpty,
    /// The system does not let Hushpen see the shortcut key.
    HomeBlocked,
    Onboarding(Step),
    Capabilities(Platform),
    /// Onboarding reopened by a revoked macOS permission.
    PermissionsChanged,
    History,
    HistoryDetail,
    /// Rows are being chosen.
    HistorySelect,
    /// The "Delete all N transcripts and their audio?" dialog.
    HistoryClear,
    /// History with a read aloud on top of the transcripts.
    HistoryRead,
    /// The detail of a read aloud, with Read aloud again in the place of Reprocess.
    HistoryReadDetail,
    /// The newest row with two learned-word suggestions stacked under it.
    HistoryLearn,
    Dictionary,
    /// Notes, a to-do list, a reminder, and a recorded call in one list.
    Notes,
    NotesEmpty,
    /// The to-do list with one thing done.
    NoteDetail,
    /// A call with a named speaker and one that has only a number.
    MeetingDetail,
    Files(FilesShot),
    Talk(TalkShot),
    Agents(AgentsShot),
    /// The speech models, with the default one and Whisper Base downloaded.
    Models,
    /// Models scrolled to the end: the cleanup and voice sections.
    ModelsBottom,
    /// The details sheet of the default speech model.
    ModelsDetails,
    /// The sheet of the TinyASR language packs.
    ModelsPacks,
    /// The speech table scrolled under the names of its columns.
    ModelsHead,
    /// "fast" in the Models search field: rows from two sections, and the others hidden.
    ModelsSearch,
    /// A Models query no model matches.
    ModelsNoMatch,
    /// Models with S1-mini downloaded: "Ready" sits in the AI model row, with no row of its own.
    ModelsCleanupReady,
    /// The add-on for long recordings under its model, as a Mac with enough memory shows it.
    ModelsLongRecordings,
    /// The Hugging Face token sheet, opened by the download of NeuTTS.
    ModelsAccess,
    /// The sheet of the voices made from a recording, over Talk back.
    Voices(VoicesShot),
    /// The Home language pop-up, which has a hundred options, so it has a search field.
    Menu(MenuShot),
    About,
    /// About scrolled to the end: the links and the copyright line.
    AboutBottom,
    /// About after Check for Updates, with what the check found under the button.
    AboutChecked,
    Settings(SettingsShot),
    /// Cleanup on the endpoint, with the failure of a test connection in its status row.
    EndpointFailure,
    /// Shortcuts with the recorder of the first slot waiting for keys, one changed shortcut
    /// with its reset button, and one shortcut off.
    ShortcutRecorder,
    /// The audio enhance sheet on its tuning page, opened by Adjust on the Custom row.
    EnhanceTune,
    /// The audio enhance sheet on Find best settings, waiting for the reading.
    EnhanceFind,
    /// The Cleanup page with AI cleanup on and an edited Notes profile.
    CleanupProfile,
    /// The prompt sheet for Qwen3.5 2B: the editable prompt and what goes with it.
    PromptQwen,
    /// The prompt sheet for S1-mini: its fixed prompt and the three trained values.
    PromptS1,
    /// The Dictionary preview sheet of the Tech terms pack.
    DictionaryPreview,
    /// About with Check for Updates reached by Tab: the keyboard focus fill on a button.
    FocusButton,
    /// Settings General with Launch at login reached by Tab: the focus fill around a switch.
    FocusSwitch,
    /// Devices with two phones and two servers in the two routes.
    Devices,
    /// Devices scrolled to the end: the paired devices under Add Device.
    DevicesBottom,
    /// Add a Device in one of its states.
    DevicesAdd(AddShot),
    /// The details of a server that unloads its models after 30 idle minutes: its speech model
    /// in memory, its cleanup model not loaded, and Load before you speak off.
    DevicesDetail,
    /// The same server with Load before you speak on and a load that failed for memory.
    DevicesKeep,
    /// The Share sheet of that server: sharing on for Home and Tailscale, two people, and the
    /// key just made for one of them.
    DevicesShare,
    /// Models with the device pop-up open: This Mac, the paired servers, and Add Device.
    ModelsDevice,
}

/// What the Add a Device sheet shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddShot {
    /// Remote: SSH and Tailscale machines in one list, and the host field.
    Remote,
    /// Remote with "nas" in the search field: only the matching machine is left.
    RemoteSearch,
    /// Online cleanup: OpenRouter, the saved key, and the free models with their last times.
    Online,
}

impl AddShot {
    pub const ALL: [AddShot; 3] = [AddShot::Remote, AddShot::RemoteSearch, AddShot::Online];

    fn key(self) -> &'static str {
        match self {
            AddShot::Remote => "devices-add-remote",
            AddShot::RemoteSearch => "devices-add-remote-search",
            AddShot::Online => "devices-add-online",
        }
    }
}

/// What a Settings baseline shows: one page, or a search across pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsShot {
    /// A page as it opens from its row on General.
    Page(SettingsPage),
    /// The end of General: the list of all other settings.
    Bottom,
    /// "audio" in the search field of General: rows of two pages.
    Search,
    /// The same words in the title bar of another page.
    SearchOnPage,
    /// A query no row matches.
    NoMatch,
    /// The bar turned off, with its ghost on the small screen.
    BarOff,
    /// General and Shortcuts while the system does not let Hushpen see the shortcut key.
    Blocked,
    KeysBlocked,
    /// A page with the rows few people change open too. No picture is kept of it.
    Unfolded(SettingsPage),
}

/// What the sheet of the user's own voices shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicesShot {
    /// A new voice before its recording.
    New,
    /// A new voice with its recording and its words, ready to save.
    Filled,
    /// The voices there are.
    List,
}

impl VoicesShot {
    pub const ALL: [VoicesShot; 3] = [VoicesShot::New, VoicesShot::Filled, VoicesShot::List];

    fn key(self) -> &'static str {
        match self {
            VoicesShot::New => "voices-new",
            VoicesShot::Filled => "voices-new-filled",
            VoicesShot::List => "voices",
        }
    }
}

/// What an open long pop-up shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuShot {
    /// Just opened: the empty search field above the first eight options.
    Open,
    /// "ch" in the field: the four languages that have it.
    Query,
    /// A query no option has: the one disabled row.
    NoMatch,
    /// The AI model menu of Cleanup, whose options say what each model can do.
    AiModel,
}

impl MenuShot {
    pub const ALL: [MenuShot; 4] = [
        MenuShot::Open,
        MenuShot::Query,
        MenuShot::NoMatch,
        MenuShot::AiModel,
    ];

    fn key(self) -> &'static str {
        match self {
            MenuShot::AiModel => "ai-model",
            MenuShot::Open => "open",
            MenuShot::Query => "search",
            MenuShot::NoMatch => "empty",
        }
    }
}

/// What a baseline of Transcribe shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesShot {
    /// No files: the drop zone and the options.
    Empty,
    /// The drop area of the window while a file is dragged over it.
    DragOver,
    /// A queue with a finished, a failed, a cancelled, a running, and a waiting file.
    Queue,
}

impl FilesShot {
    pub const ALL: [FilesShot; 3] = [FilesShot::Empty, FilesShot::DragOver, FilesShot::Queue];

    fn name(self) -> &'static str {
        match self {
            FilesShot::Empty => "files",
            FilesShot::DragOver => "files-drag-over",
            FilesShot::Queue => "files-queue",
        }
    }
}

/// What a baseline of Agents shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentsShot {
    /// Three agents, a test that got its answer, and four requests.
    Found,
    /// No agent on this computer and no request yet, with a part that is off.
    Quiet,
    /// Read text aloud without a voice model.
    NoVoice,
    /// The sheet of all requests.
    All,
    /// The two lists in the least window, where the page is scrolled to its end.
    Low,
}

impl AgentsShot {
    /// Those of the normal window.
    pub const ALL: [AgentsShot; 4] = [
        AgentsShot::Found,
        AgentsShot::Quiet,
        AgentsShot::NoVoice,
        AgentsShot::All,
    ];

    fn name(self) -> &'static str {
        match self {
            AgentsShot::Found => "agents",
            AgentsShot::Quiet => "agents-quiet",
            AgentsShot::NoVoice => "agents-no-voice",
            AgentsShot::All => "agents-all",
            AgentsShot::Low => "agents-low",
        }
    }
}

/// The server of the Agents page: a fixed address, its agents, and the requests of a day.
struct Desk(AgentsShot);

impl agents_page::Server for Desk {
    fn address(&self) -> Result<String, String> {
        Ok("http://127.0.0.1:52814/v1".to_owned())
    }
    fn key(&self) -> Result<String, String> {
        Ok("made-up".to_owned())
    }
    fn new_key(&self) -> Result<(), String> {
        Ok(())
    }
    fn test(&self, _: Part) -> Result<TestResult, String> {
        Ok(TestResult {
            answer: "Oat milk, sourdough, two avocados.".to_owned(),
            ms: 420,
        })
    }
    fn recent(&self, count: usize) -> Vec<Recent> {
        if self.0 == AgentsShot::Quiet {
            return Vec::new();
        }
        // The times are of today, so the page shows them without a day.
        let now = history::now_ms().div_euclid(1000);
        let offset = hushpen_platform::local_time::utc_offset_seconds(now);
        let midnight = (now + offset).div_euclid(86_400) * 86_400 - offset;
        [
            ("Claude Code", "transcribe", 11 * 60 + 42, 420, 200),
            ("Codex", "speak", 11 * 60 + 20, 1_300, 200),
            ("LM Studio", "clean", 10 * 60 + 58, 900, 200),
            ("Claude Code", "history", 10 * 60 + 31, 2, 403),
            ("Cursor", "ask", 9 * 60 + 5, 14_200, 200),
            ("Codex", "transcribe", 8 * 60 + 47, 60, 429),
            ("Hushpen test", "clean", 8 * 60 + 12, 700, 200),
        ]
        .into_iter()
        .take(count)
        .map(|(agent, part, minute, ms, code)| Recent {
            agent: agent.to_owned(),
            part,
            unix_ms: u64::try_from((midnight + minute * 60) * 1000).expect("a time after 1970"),
            ms,
            code,
            done: code == 200,
        })
        .collect()
    }
    fn clear(&self) -> Result<(), String> {
        Ok(())
    }
    fn skills(&self) -> Vec<(&'static str, SkillState)> {
        let mut skills = vec![("Shared", SkillState::Missing)];
        if self.0 != AgentsShot::Quiet {
            skills.extend([
                ("Claude Code", SkillState::Outdated),
                ("Codex", SkillState::Current),
                ("Cursor", SkillState::Missing),
            ]);
        }
        skills
    }
    fn install(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn moved(&self) -> bool {
        false
    }
    fn ask_paused(&self) -> bool {
        false
    }
}

/// What a baseline of Talk back shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkShot {
    /// No text yet: the ways to get one.
    Empty,
    /// No text yet, with the texts that were read before.
    Recent,
    /// The text in the middle of its read, with the mark on the sentence that sounds.
    Reading,
    /// After Play, before the first sound.
    Starting,
    /// The list of the voice models.
    Models,
    /// Heart blended with Adam, and Advanced open at the blend.
    Mix,
    /// The open Blend with pop-up searched for `@female >=c+`: female voices of C+ and better.
    MixMenu,
    /// NeuTTS with the voices the user made first.
    Neutts,
    /// No voice model is downloaded yet.
    NoModel,
    /// A sound dragged over the page: text at the left, a voice at the right.
    Drop,
}

impl TalkShot {
    pub const ALL: [TalkShot; 10] = [
        TalkShot::Empty,
        TalkShot::Recent,
        TalkShot::Reading,
        TalkShot::Starting,
        TalkShot::Models,
        TalkShot::Mix,
        TalkShot::MixMenu,
        TalkShot::Neutts,
        TalkShot::NoModel,
        TalkShot::Drop,
    ];

    fn mixes(self) -> bool {
        matches!(self, TalkShot::Mix | TalkShot::MixMenu)
    }

    fn name(self) -> &'static str {
        match self {
            TalkShot::Empty => "talk-back-empty",
            TalkShot::Recent => "talk-back-recent",
            TalkShot::Reading => "talk-back",
            TalkShot::Starting => "talk-back-starting",
            TalkShot::Models => "talk-back-models",
            TalkShot::Mix => "talk-back-mix",
            TalkShot::MixMenu => "talk-back-mix-menu",
            TalkShot::Neutts => "talk-back-neutts",
            TalkShot::NoModel => "talk-back-no-model",
            TalkShot::Drop => "talk-back-drop",
        }
    }
}

impl SettingsShot {
    pub const ALL: [SettingsShot; 16] = [
        SettingsShot::Page(SettingsPage::General),
        SettingsShot::Page(SettingsPage::Shortcuts),
        SettingsShot::Page(SettingsPage::Sound),
        SettingsShot::Page(SettingsPage::Dictation),
        SettingsShot::Page(SettingsPage::Cleanup),
        SettingsShot::Page(SettingsPage::ReadAloud),
        SettingsShot::Page(SettingsPage::Calls),
        SettingsShot::Page(SettingsPage::Permissions),
        SettingsShot::Page(SettingsPage::App),
        SettingsShot::Bottom,
        SettingsShot::Search,
        SettingsShot::SearchOnPage,
        SettingsShot::NoMatch,
        SettingsShot::BarOff,
        SettingsShot::Blocked,
        SettingsShot::KeysBlocked,
    ];

    fn key(self) -> &'static str {
        match self {
            SettingsShot::Page(page) | SettingsShot::Unfolded(page) => page.key(),
            SettingsShot::Bottom => "general-bottom",
            SettingsShot::Search => "search",
            SettingsShot::SearchOnPage => "search-page",
            SettingsShot::NoMatch => "search-empty",
            SettingsShot::BarOff => "dictation-bar-off",
            SettingsShot::Blocked => "general-blocked",
            SettingsShot::KeysBlocked => "shortcuts-blocked",
        }
    }
}

impl Scene {
    pub fn name(self) -> String {
        match self {
            Scene::Shell => "shell".into(),
            Scene::Home => "home".into(),
            Scene::HomeRecent => "home-recent".into(),
            Scene::HomeEmpty => "home-empty".into(),
            Scene::HomeBlocked => "home-blocked".into(),
            Scene::Onboarding(step) => format!("onboarding-{}", step.key()),
            Scene::Capabilities(Platform::Windows) => "onboarding-windows-permissions".into(),
            Scene::Capabilities(_) => "onboarding-wayland-permissions".into(),
            Scene::PermissionsChanged => "onboarding-permissions-changed".into(),
            Scene::History => "history".into(),
            Scene::HistoryDetail => "history-detail".into(),
            Scene::HistorySelect => "history-select".into(),
            Scene::HistoryClear => "history-clear".into(),
            Scene::HistoryRead => "history-read".into(),
            Scene::HistoryLearn => "history-learn".into(),
            Scene::HistoryReadDetail => "history-read-detail".into(),
            Scene::Dictionary => "dictionary".into(),
            Scene::Notes => "notes".into(),
            Scene::NotesEmpty => "notes-empty".into(),
            Scene::NoteDetail => "notes-detail".into(),
            Scene::MeetingDetail => "notes-meeting".into(),
            Scene::Files(shot) => shot.name().into(),
            Scene::Talk(shot) => shot.name().into(),
            Scene::Agents(shot) => shot.name().into(),
            Scene::Models => "models".into(),
            Scene::ModelsBottom => "models-bottom".into(),
            Scene::ModelsDetails => "models-details".into(),
            Scene::ModelsPacks => "models-packs".into(),
            Scene::ModelsHead => "models-head".into(),
            Scene::ModelsSearch => "models-search".into(),
            Scene::ModelsNoMatch => "models-search-empty".into(),
            Scene::ModelsCleanupReady => "models-cleanup-ready".into(),
            Scene::ModelsLongRecordings => "models-long-recordings".into(),
            Scene::ModelsAccess => "models-access".into(),
            Scene::Voices(shot) => shot.key().into(),
            Scene::Menu(shot) => format!("menu-{}", shot.key()),
            Scene::About => "about".into(),
            Scene::AboutBottom => "about-bottom".into(),
            Scene::AboutChecked => "about-checked".into(),
            Scene::Settings(shot) => format!("settings-{}", shot.key()),
            Scene::EndpointFailure => "settings-cleanup-endpoint-failure".into(),
            Scene::ShortcutRecorder => "shortcut-recorder".into(),
            Scene::FocusButton => "focus-button".into(),
            Scene::FocusSwitch => "focus-switch".into(),
            Scene::EnhanceTune => "settings-enhance".into(),
            Scene::EnhanceFind => "settings-enhance-find".into(),
            Scene::CleanupProfile => "settings-cleanup-profile".into(),
            Scene::PromptQwen => "settings-prompt-qwen".into(),
            Scene::PromptS1 => "settings-prompt-s1-mini".into(),
            Scene::DictionaryPreview => "dictionary-pack-preview".into(),
            Scene::Devices => "devices".into(),
            Scene::DevicesBottom => "devices-bottom".into(),
            Scene::DevicesAdd(shot) => shot.key().into(),
            Scene::DevicesDetail => "devices-detail".into(),
            Scene::DevicesKeep => "devices-detail-keep".into(),
            Scene::DevicesShare => "devices-share".into(),
            Scene::ModelsDevice => "models-device".into(),
        }
    }

    pub fn shell_and_onboarding() -> Vec<Scene> {
        let mut scenes = vec![
            Scene::Shell,
            Scene::Home,
            Scene::HomeEmpty,
            Scene::HomeBlocked,
        ];
        scenes.extend(Step::ALL.into_iter().map(Scene::Onboarding));
        scenes.push(Scene::PermissionsChanged);
        scenes.extend([
            Scene::Capabilities(Platform::Windows),
            Scene::Capabilities(Platform::Linux),
        ]);
        scenes
    }

    pub fn views() -> Vec<Scene> {
        let mut scenes = vec![
            Scene::History,
            Scene::HistoryDetail,
            Scene::HistorySelect,
            Scene::HistoryClear,
            Scene::HistoryRead,
            Scene::HistoryLearn,
            Scene::HistoryReadDetail,
            Scene::Dictionary,
            Scene::Notes,
            Scene::NotesEmpty,
            Scene::NoteDetail,
            Scene::MeetingDetail,
            Scene::Models,
            Scene::ModelsBottom,
            Scene::ModelsDetails,
            Scene::ModelsPacks,
            Scene::ModelsHead,
            Scene::ModelsSearch,
            Scene::ModelsNoMatch,
            Scene::ModelsCleanupReady,
            Scene::ModelsLongRecordings,
            Scene::ModelsAccess,
            Scene::About,
            Scene::AboutBottom,
            Scene::AboutChecked,
        ];
        scenes.extend(VoicesShot::ALL.into_iter().map(Scene::Voices));
        scenes.extend(MenuShot::ALL.into_iter().map(Scene::Menu));
        scenes.extend(FilesShot::ALL.into_iter().map(Scene::Files));
        scenes.extend(Self::talk());
        scenes.extend(SettingsShot::ALL.into_iter().map(Scene::Settings));
        scenes.push(Scene::EndpointFailure);
        scenes.push(Scene::ShortcutRecorder);
        scenes.push(Scene::FocusButton);
        scenes.push(Scene::FocusSwitch);
        scenes.push(Scene::EnhanceTune);
        scenes.push(Scene::EnhanceFind);
        scenes.push(Scene::CleanupProfile);
        scenes.push(Scene::PromptQwen);
        scenes.push(Scene::PromptS1);
        scenes.push(Scene::DictionaryPreview);
        scenes.extend(Self::devices());
        scenes
    }

    /// The system keeps the shortcut keys from Hushpen.
    fn no_keys(self) -> bool {
        matches!(
            self,
            Scene::HomeBlocked | Scene::Settings(SettingsShot::Blocked | SettingsShot::KeysBlocked)
        )
    }

    /// Talk back in each of its states.
    pub fn talk() -> Vec<Scene> {
        TalkShot::ALL.into_iter().map(Scene::Talk).collect()
    }

    fn on_devices(self) -> bool {
        matches!(
            self,
            Scene::Devices
                | Scene::DevicesBottom
                | Scene::DevicesAdd(_)
                | Scene::DevicesDetail
                | Scene::DevicesKeep
                | Scene::DevicesShare
                | Scene::EndpointFailure
        )
    }

    pub fn devices() -> Vec<Scene> {
        let mut scenes = vec![Scene::Devices, Scene::DevicesBottom];
        scenes.extend(AddShot::ALL.into_iter().map(Scene::DevicesAdd));
        scenes.extend([
            Scene::DevicesDetail,
            Scene::DevicesKeep,
            Scene::DevicesShare,
            Scene::ModelsDevice,
        ]);
        scenes
    }

    pub fn all() -> Vec<Scene> {
        let mut scenes = Self::shell_and_onboarding();
        scenes.extend(Self::views());
        // Only the test of Home captures it.
        scenes.push(Scene::HomeRecent);
        // Agents has a test of its own.
        scenes.extend(AgentsShot::ALL.into_iter().map(Scene::Agents));
        scenes
    }

    /// Whether the scene is one of the views whose rows stay one line plus one secondary line:
    /// History, Dictionary, Models, and About. Home and onboarding have their own panels (a level
    /// meter, a transcript box) that are taller on purpose, and in the narrow cards of Settings
    /// the help of a row takes a second line.
    pub fn has_rows(self) -> bool {
        !matches!(
            self,
            Scene::Shell
                | Scene::Home
                | Scene::HomeRecent
                | Scene::HomeEmpty
                | Scene::HomeBlocked
                | Scene::Menu(_)
                | Scene::Onboarding(_)
                | Scene::Capabilities(_)
                | Scene::PermissionsChanged
                | Scene::Settings(_)
                | Scene::CleanupProfile
                | Scene::ShortcutRecorder
                | Scene::FocusSwitch
                // The two cards of Talk back hold a text, a player and a list of voices. The sheets
                // of the voices open over them.
                | Scene::Talk(_)
                | Scene::Voices(_)
        )
    }

    /// Whether a sheet floats over the page, so the scrim dims the whole window.
    pub fn has_sheet(self) -> bool {
        matches!(
            self,
            Scene::ModelsDetails
                | Scene::ModelsPacks
                | Scene::ModelsAccess
                | Scene::Voices(_)
                | Scene::EnhanceTune
                | Scene::EnhanceFind
                | Scene::PromptQwen
                | Scene::PromptS1
                | Scene::DictionaryPreview
                | Scene::DevicesAdd(_)
                | Scene::DevicesDetail
                | Scene::DevicesKeep
                | Scene::DevicesShare
                | Scene::Agents(AgentsShot::All)
        )
    }
}

/// What the keys report while the system does not allow them.
fn denied() -> hushpen_platform::keys::Unavailable {
    hushpen_platform::keys::Unavailable::new(
        hushpen_platform::keys::Reason::Permission,
        hushpen_platform::keys::NEEDS_PERMISSION,
    )
}

/// The text of the transcripts a History scene shows, newest first. An empty one is a failure.
const NAMES: [&str; 8] = [
    "Send the draft to Priya before lunch and ask if the numbers still match.",
    "Remind me to call the dentist on Thursday afternoon.",
    "Meeting notes: ship the new dictionary view on Friday, then review the models page.",
    "",
    "Interview with the maintainers, part one.",
    "Buy oat milk, coffee, and two lemons on the way home.",
    "The quarterly numbers look fine, but the second chart needs a clearer title.",
    "Thanks for the quick reply. I will send the invoice tomorrow morning.",
];

/// The servers of the Devices scenes, in the order they were paired.
fn seed_devices(storage: &Storage) {
    let device =
        |id: &str, name: &str, os: Os, transport: Transport, unload_rule, serves| RemoteDevice {
            device: Device {
                id: id.into(),
                name: name.into(),
                os,
                serves,
            },
            address: "192.168.1.24:47321".into(),
            static_public_key: [7; 32],
            transport,
            unload_rule,
            speech_model: None,
        };
    let both = Serves {
        speech: true,
        cleanup: true,
    };
    let speech = Serves {
        speech: true,
        cleanup: false,
    };
    let remote = RemoteSettings {
        endpoints: vec![],
        enabled: true,
        no_local_models: false,
        devices: vec![
            device(
                "garage",
                "Garage server",
                Os::Linux,
                Transport::Lan,
                UnloadRule::KeepLoaded,
                both,
            ),
            device(
                "office",
                "Office server",
                Os::Linux,
                Transport::Ssh {
                    host: "office".into(),
                    tunnel: false,
                },
                UnloadRule::AfterIdle(30),
                both,
            ),
            device(
                "mini",
                "Mac mini",
                Os::Mac,
                Transport::Lan,
                UnloadRule::KeepLoaded,
                speech,
            ),
            device(
                "studio",
                "Studio PC",
                Os::Linux,
                Transport::Tailscale,
                UnloadRule::WhenMemoryLow,
                both,
            ),
        ],
        routes: Routes {
            speech: vec!["garage".into(), "office".into(), "mini".into()],
            cleanup: vec![
                "office".into(),
                ONLINE.into(),
                "garage".into(),
                "studio".into(),
            ],
        },
    };
    storage
        .settings
        .set_remote(&remote)
        .expect("store the devices");
    // Online cleanup on OpenRouter, with a saved key and a fresh list, so nothing is fetched.
    for (key, value) in [
        ("cleanup.online.service", "openrouter"),
        ("cleanup.online.model", "nvidia/nemotron-3.5-lightning:free"),
    ] {
        storage
            .settings
            .set(key, json!(value))
            .expect("store the online setting");
    }
    storage
        .secrets
        .set_online_api_key(Some("sk-or-pixel"), hushpen_core::endpoint::OPENROUTER_URL)
        .expect("store the key");
    let path = hushpen_app::online_models::path(&storage.data);
    let body = include_str!("../../../hushpen-core/tests/fixtures/openrouter-models.json");
    hushpen_app::online_models::store(&path, body, hushpen_app::online_models::now())
        .expect("store the free models");
    hushpen_app::online_models::note_speed(&path, "nvidia/nemotron-3.5-lightning:free", 1480);
    hushpen_app::online_models::note_speed(&path, "openrouter/free", 1906);
}

/// What the last probe of each device found: two answer, one is not reachable, and a server
/// unloaded its models.
fn device_health() -> BTreeMap<String, Health> {
    let now = monotonic_ms();
    [
        ("garage", Probe::Ready { latency_ms: 38 }),
        ("office", Probe::Ready { latency_ms: 112 }),
        ("mini", Probe::Unreachable),
        ("studio", Probe::Asleep),
    ]
    .into_iter()
    .map(|(id, probe)| {
        let mut health = Health::default();
        health.record(probe, now);
        (id.to_owned(), health)
    })
    .collect()
}

/// The machines that Remote lists, or the online cleanup of the other tab.
fn stage_add_sheet(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    devices: &Entity<Devices>,
    shot: AddShot,
) {
    // One machine is in both the SSH config and Tailscale and shows once.
    let ssh_config = "Host studio\n  HostName studio.local\nHost office\n  HostName 100.101.12.4\n";
    let tailscale = r#"{"Peer":{"a":{"HostName":"office","DNSName":"office.tail1234.ts.net.","TailscaleIPs":["100.101.12.4"]},"b":{"HostName":"home-nas","DNSName":"home-nas.tail1234.ts.net.","TailscaleIPs":["100.88.3.17"]}}}"#;
    let machines = remote_hosts(ssh_config, tailscale).expect("a Tailscale status");
    cx.update_window(handle, |_, _, cx| {
        devices.update(cx, |devices, cx| match shot {
            AddShot::Remote | AddShot::RemoteSearch => {
                devices.set_hosts(machines, cx);
                devices.select_method(AddMethod::Remote, cx);
            }
            AddShot::Online => devices.select_method(AddMethod::Online, cx),
        })
    })
    .expect("show the sheet");
    cx.run_until_parked();
    if shot == AddShot::RemoteSearch {
        click(cx, handle, "devices.add.search");
        cx.update_window(handle, |_, window, cx| window.input("nas", cx))
            .expect("type the query");
        cx.run_until_parked();
    }
}

/// The newest transcript, in Unix milliseconds: 2025-06-01 09:15 UTC.
const FIRST_AT: i64 = 1_748_769_300_000;

/// The day Home takes as today in every capture: Thursday 2026-11-19, in days since 1970.
pub const SHOWCASE_TODAY: i64 = 20_776;
const MINUTE_MS: i64 = 60_000;

/// Everyday dictations for the Home history: messages, notes, code requests, and searches.
const EVERYDAY: [&str; 30] = [
    "Sounds good, let's move the review to Thursday afternoon so everyone has time to read the draft first.",
    "Can you send me the latest version of the slides when you get a chance? I want to check the numbers on page four.",
    "Reminder to renew the car insurance before the end of the month and compare at least two other quotes.",
    "Refactor this function so it returns early when the list is empty, and add a short comment explaining why.",
    "Thanks for the quick turnaround on this, it looks great. Only small thing is the logo feels a bit too big on mobile.",
    "Meeting notes: launch moves one week, design review on Monday, and support needs the new help articles by Friday.",
    "best noise cancelling headphones for long flights under three hundred dollars",
    "Write a unit test for the date parser that covers leap years, empty input, and a time zone offset.",
    "Hey, are we still on for dinner on Saturday? I can book the table for seven if that works for you.",
    "The build is green again. The failure was a flaky network test, so I added a retry and opened a ticket to fix it properly.",
    "Idea for the blog post: what we learned from moving our whole team to async standups for three months.",
    "Please review the pull request when you have a minute, the main change is in the upload queue.",
    "Pick up the dry cleaning, buy printer paper, and call the dentist to move the appointment to next week.",
    "how long to boil eggs for soft yolk",
    "I looked into the slow page load. Most of the time goes to three large images, so I will compress them and lazy load the rest.",
    "Happy birthday! Hope you have a relaxing day and that someone else does the dishes tonight.",
    "Add a dark mode toggle to the settings screen and remember the choice after a restart.",
    "Quick update: the client approved the new timeline, so we can start the second phase on Monday.",
    "Book ideas for the trip: a light novel, something about history, and one cookbook for inspiration.",
    "Let me know if you need anything else from my side before the release goes out tomorrow morning.",
    "Rename the variable to something clearer and split the long condition into two named checks.",
    "Weekly goals: finish the onboarding flow, write the release notes, and clean up the old feature flags.",
    "weather this weekend in the mountains",
    "I'm running a few minutes late, grab a seat and I'll be there by quarter past.",
    "Summary of the customer call: they love the export feature but want a way to schedule it every Monday.",
    "Draft reply: thanks for reaching out, we are looking into it and will get back to you by end of day.",
    "Move the retry logic into its own helper so the upload and download paths can share it.",
    "Shopping list: coffee beans, oat milk, bananas, pasta, and something nice for dessert.",
    "Great question. The short answer is yes, but it needs a small change to how we store the settings.",
    "Note to self: the second draft reads much better when the summary comes first and the details after.",
];
const APPS: [&str; 9] = [
    "Slack", "Mail", "Notes", "Cursor", "Chrome", "Messages", "Notion", "Linear", "Obsidian",
];
/// The five newest dictations, which the Recent group shows: (minute of today, app, text).
const RECENT_ROWS: [(i64, &str, &str); 5] = [
    (
        9 * 60 + 57,
        "Chrome",
        "best hiking trails near the coast with easy parking and a short loop",
    ),
    (
        10 * 60 + 21,
        "Notes",
        "Groceries for the weekend: oat milk, sourdough, two avocados, coffee beans, and something for dessert.",
    ),
    (
        10 * 60 + 48,
        "Cursor",
        "Add a retry with exponential backoff to the upload function and log the final error if all three attempts fail.",
    ),
    (
        11 * 60 + 5,
        "Mail",
        "Hi team, attached is the updated launch checklist. Please flag anything that looks off by Friday.",
    ),
    (
        11 * 60 + 32,
        "Slack",
        "Running about ten minutes late for standup, start without me and I'll catch up on the notes after.",
    ),
];

/// About eight months of everyday use for Home: a slow start, more days and words each month, a
/// 12-day streak up to today, and a few dictations this morning. A fixed seed keeps it the same.
fn seed_showcase(storage: &Storage) {
    let mut seed: u64 = 0x5eed_2026;
    let mut next = move |below: i64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as i64 % below
    };
    let mut count = 0;
    let mut save = |at: i64, app: &str, text: &str, wpm: i64| {
        let words = history::word_count(Some(text));
        let row = Row {
            id: format!("home-{count}"),
            created_at: at,
            kind: "dictation".into(),
            status: "completed".into(),
            duration_ms: words * MINUTE_MS / wpm,
            model_id: Some(hushpen_core::catalog::SPEECH_UNIFIED.into()),
            language_detected: Some("en".into()),
            raw_text: Some(text.to_owned()),
            rule_text: Some(text.to_owned()),
            final_text: Some(text.to_owned()),
            insert_outcome: Some("pasted".into()),
            target_app: Some(app.to_owned()),
            ..Row::default()
        };
        count += 1;
        history::save(&storage.database, &row, &[]).expect("save a transcript");
        words
    };
    for back in (0..238).rev() {
        let day = SHOWCASE_TODAY - back;
        let weekend = (day + 3).rem_euclid(7) >= 5;
        let weeks = back / 7;
        // The current streak is 12 days; an earlier run of 19 days is the best.
        let chance = match (back, weekend) {
            (0..12, _) | (40..59, _) => 100,
            (12 | 39 | 59, _) => 0,
            (_, true) if weeks > 20 => 10,
            (_, true) => 35,
            _ if weeks > 26 => 35,
            _ if weeks > 16 => 60,
            _ if weeks > 8 => 80,
            _ => 90,
        };
        if next(100) >= chance {
            continue;
        }
        let mut target = (150 + (33 - weeks) * 18) * (30 + next(170)) / 100;
        if weekend {
            target /= 2;
        }
        // This morning stops before the Recent rows; the rest of a day ends by 19:30.
        let (mut minute, end) = if back == 0 {
            (8 * 60 + 20, 9 * 60 + 50)
        } else {
            (8 * 60 + next(60), 19 * 60 + 30)
        };
        let start = day * 86_400_000;
        let mut words = 0;
        while words < target && minute < end {
            let text = EVERYDAY[next(EVERYDAY.len() as i64) as usize];
            let app = APPS[next(APPS.len() as i64) as usize];
            words += save(start + minute * MINUTE_MS, app, text, 130 + next(40));
            minute += 4 + next(46);
        }
        if back == 0 {
            for (minute, app, text) in RECENT_ROWS {
                save(start + minute * MINUTE_MS, app, text, 130 + next(40));
            }
        }
    }
}

fn seed_history(storage: &Storage) {
    // The seeded transcripts are old; the default retention would take their audio.
    storage
        .settings
        .set("history.audioRetention", json!("forever"))
        .expect("keep the audio");
    for (index, text) in NAMES.iter().enumerate() {
        let id = format!("row-{index}");
        let mut row = Row {
            id: id.clone(),
            created_at: FIRST_AT - index as i64 * 3_600_000,
            kind: "dictation".into(),
            status: "completed".into(),
            duration_ms: 2_000 + index as i64 * 700,
            model_id: Some("base-q5_1".into()),
            language_detected: Some("en".into()),
            raw_text: Some(format!("{} um", text.to_lowercase())),
            rule_text: Some((*text).to_owned()),
            final_text: Some((*text).to_owned()),
            insert_outcome: Some("pasted".into()),
            target_app: Some("Firefox".into()),
            ..Row::default()
        };
        match index {
            0 => {
                let relative = format!("audio/{id}.wav");
                let path = storage.data.root().join(&relative);
                std::fs::create_dir_all(path.parent().expect("a folder")).expect("audio folder");
                std::fs::write(&path, b"wav").expect("an audio file");
                row.audio_path = Some(relative);
                row.llm_text = Some(
                    "Send the draft to Priya before lunch, and ask if the numbers still match."
                        .into(),
                );
                row.llm_outcome = Some("used".into());
            }
            1 => row.insert_outcome = Some("copied_only".into()),
            3 => {
                row.status = "failed".into();
                row.error_code = Some(ENGINE_BAD_AUDIO.into());
                row.raw_text = None;
                row.rule_text = None;
                row.final_text = None;
                row.insert_outcome = None;
            }
            4 => {
                row.kind = "import".into();
                row.source_name = Some("Interview.wav".into());
                row.target_app = None;
                row.insert_outcome = None;
                row.duration_ms = 183_000;
            }
            5 => {
                row.status = "cancelled".into();
                row.insert_outcome = None;
            }
            _ => {}
        }
        history::save(&storage.database, &row, &[]).expect("save a transcript");
    }
}

/// A read aloud half an hour after the newest transcript, so it leads the list.
fn seed_read(storage: &Storage) {
    let id = "read-0";
    let relative = format!("audio/{id}.wav");
    let path = storage.data.root().join(&relative);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("audio folder");
    std::fs::write(&path, b"wav").expect("an audio file");
    let row = Row {
        id: id.into(),
        created_at: FIRST_AT + 1_800_000,
        kind: "read".into(),
        status: "completed".into(),
        duration_ms: 9_400,
        model_id: Some("kokoro".into()),
        language_requested: Some("en".into()),
        final_text: Some(READ_TEXT.into()),
        insert_outcome: Some("none".into()),
        source_name: Some("Heart".into()),
        audio_path: Some(relative),
        ..Row::default()
    };
    history::save(&storage.database, &row, &[]).expect("save a read aloud");
}

/// A made-up name the user fixed, and a real word that only AI cleanup may change.
fn seed_suggestions(storage: &Storage) {
    use hushpen_store::suggestion::{self, Kind};
    for (heard, write, kind) in [
        ("pria", "Priya", Kind::Word),
        ("launch", "lunch", Kind::Real),
    ] {
        suggestion::add(&storage.database, "row-0", heard, write, kind)
            .expect("save a suggestion")
            .expect("a new suggestion");
    }
}

/// Read aloud on Kokoro: Heart at 70 blended with Adam at 30.
fn seed_kokoro_mix(storage: &Storage) {
    let settings = &storage.settings;
    for (key, value) in [
        ("readAloud.voice.kokoro", json!("af_heart")),
        ("readAloud.voice.kokoroWeight", json!(70)),
        ("readAloud.voice.kokoroBlend", json!("am_adam:30")),
    ] {
        settings.set(key, value).expect("store a Kokoro setting");
    }
}

/// NeuTTS and its voice encoder downloaded, and the voice model of Read aloud.
fn seed_neutts(storage: &Storage) {
    let catalog = hushpen_core::catalog::embedded();
    let model = catalog.voice(neutts::MODEL_ID).expect("NeuTTS");
    let encoder = catalog
        .voice_extra(neutts::ENCODER_ID)
        .expect("the voice encoder");
    for entry in [model, encoder] {
        let folder = storage.data.tts_models_dir().join(entry.voice_folder());
        seed_files(&folder, entry);
    }
}

/// Two voices the user made, the newest one in French.
fn seed_voices(storage: &Storage) {
    let library = Library::new(storage.data.voices_dir());
    for (name, words, language, seconds, at) in [
        ("My voice", "The bus was late again.", "en", 6, 0),
        ("Priya", "Le bus est encore en retard.", "fr", 7, 1),
    ] {
        let reference = neutts::Reference::new(words, language).expect("the words of a voice");
        let at = u64::try_from(FIRST_AT).expect("a time") + at * 86_400_000;
        let draft = library
            .begin(name, reference, seconds * 1_000, at)
            .expect("begin a voice");
        for file in [neutts::CLIP_FILE, neutts::VOICE_FILE] {
            std::fs::write(draft.folder().join(file), b"voice").expect("write a voice file");
        }
        draft.finish().expect("add the voice");
    }
}

/// A file that was read for a minute, a text heard to its end, and one stopped in its middle.
fn seed_reads(storage: &Storage) {
    for (index, (name, text, voice, at_ms, total_ms)) in [
        (
            None,
            "Chapter 4, notes on sleep and memory",
            "Emma",
            478_000,
            1_138_000,
        ),
        (
            None,
            "Draft reply to the landlord about the lease",
            "Heart",
            95_000,
            95_000,
        ),
        (
            Some("rivers.md"),
            "Rivers almost never run straight.",
            "Heart",
            30_000,
            270_000,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let row = history::Row {
            id: format!("read-{index}"),
            created_at: FIRST_AT + index as i64 * 60_000,
            kind: "read".into(),
            status: "completed".into(),
            duration_ms: total_ms as i64,
            model_id: Some("kokoro".into()),
            final_text: Some(text.into()),
            source_name: Some(voice.into()),
            audio_path: Some(format!("audio/read-{index}.wav")),
            facts: Some(history::Facts {
                read: Some(history::ReadPlace {
                    at_ms,
                    total_ms,
                    name: name.map(str::to_owned),
                    ..history::ReadPlace::default()
                }),
                ..history::Facts::default()
            }),
            ..history::Row::default()
        };
        // A start drops the sound of a row whose file is gone.
        let folder = storage.data.audio_dir();
        std::fs::create_dir_all(&folder).expect("make the audio folder");
        let file = folder.join(format!("read-{index}.wav"));
        hushpen_audio::write_wav(&file, 24_000, &[0.0; 2_400]).expect("write the sound");
        history::save(&storage.database, &row, &[]).expect("save a read");
    }
}

/// A call, then a to-do list with one thing done, a reminder, and a note, newest first.
fn seed_notes(storage: &Storage) {
    let db = &storage.database;
    let mut call = meeting::begin(Some("zoom"), "Zoom meeting", true, FIRST_AT);
    call.state = meeting::State::Waiting;
    call.duration_ms = 1_934_000;
    meeting::save(db, &call).expect("save a meeting");
    let turns = [
        (0, 0, "Shall we start with the budget?"),
        (
            6_000,
            1,
            "Yes. The hosting costs went up by a third since the summer.",
        ),
        (
            15_000,
            2,
            "I can send the numbers today, and a list of what we could turn off.",
        ),
        (24_000, 0, "Good. Then we decide on Friday."),
    ];
    let turns = turns.map(|(start_ms, speaker, text)| meeting::Turn {
        start_ms,
        end_ms: start_ms + 5_000,
        speaker,
        text: text.to_owned(),
    });
    let labels = [(0, "You"), (1, "Speaker 1"), (2, "Speaker 2")];
    let labels = labels.map(|(number, label)| (number, label.to_owned()));
    meeting::write_down(db, &call.id, &turns, &labels).expect("write a meeting down");
    meeting::name_speaker(db, &call.id, 1, "Priya").expect("name a speaker");
    for (index, (kind, spoken)) in [
        (
            Kind::Todo,
            "Buy milk, call the dentist, and send the invoice.",
        ),
        (Kind::Reminder, "Water the plants tomorrow at nine."),
        (
            Kind::Note,
            "The door code of the office is on the last page of the lease.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let at = FIRST_AT - (index as i64 + 1) * 3_600_000;
        let note = note::Note::new(structure(kind, spoken), spoken, "dictation", at);
        note::save(db, &note, &[]).expect("save a note");
        if kind == Kind::Todo {
            note::set_done(db, &note.id, 0, true, at).expect("tick a thing to do");
        }
    }
}

fn seed_dictionary(storage: &Storage) {
    for (phrase, heard) in [
        ("Hushpen", "hush pen"),
        ("Priya Raghavan", "pria ragavan"),
        ("Kubernetes", "cooper netties"),
        ("PostgreSQL", ""),
    ] {
        hushpen_store::dictionary::add(&storage.database, phrase, Some(heard))
            .expect("add a dictionary entry");
    }
}

/// The files of the queue scene and their sizes, in the order they are added. The runner gives
/// them, in turn, a result, a refusal, a cancel, a job that stays at 40%, and one that waits
/// behind it.
const QUEUE_FILES: [(&str, u64); 5] = [
    ("Planning call.m4a", 3_400_000),
    ("Voice memo.opus", 820_000),
    ("Lecture 4.mp3", 48_200_000),
    ("Interview.wav", 212_000_000),
    ("Podcast episode.flac", 1_340_000_000),
];

/// The first report of a job the engine child opened: the length from the headers.
fn length_report() -> ImportProgress {
    ImportProgress {
        fraction: 0.0,
        audio_ms: Some(47 * 60_000 + 12_000),
    }
}

/// The text the Read aloud scene types.
const READ_TEXT: &str = "Hushpen reads this text aloud with the voice you pick. Long texts are \
                         read in parts, and the first part plays while the rest is made.";

/// What a voice of a scene does when it is asked to speak.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Speaks {
    /// The model is not on this computer.
    No,
    /// The first sound never comes, so a capture shows the wait for it.
    Never,
    /// The sound of a text comes at once.
    AtOnce,
}

impl Speaks {
    fn of(scene: Scene) -> Self {
        match scene {
            Scene::Talk(TalkShot::NoModel) | Scene::Agents(AgentsShot::NoVoice) => Speaks::No,
            Scene::Talk(TalkShot::Reading) => Speaks::AtOnce,
            _ => Speaks::Never,
        }
    }

    fn speak(self, text: &str) -> Result<Pcm, SpeechError> {
        if self == Speaks::Never {
            loop {
                std::thread::park();
            }
        }
        Ok(Pcm {
            rate: hushpen_speech::SAMPLE_RATE,
            samples: vec![0.0; text.len() * hushpen_speech::SAMPLE_RATE as usize / 15],
        })
    }
}

/// Kokoro as the app lists it: the English voices of the model.
struct KokoroVoices(Speaks);

impl SpeechEngine for KokoroVoices {
    fn voices(&self) -> Result<Vec<Voice>, SpeechError> {
        if self.0 == Speaks::No {
            let code = hushpen_core::error::SPEECH_UNAVAILABLE;
            return Err(SpeechError::new(code, "no model"));
        }
        Ok(hushpen_core::kokoro::VOICES
            .iter()
            .map(|voice| Voice {
                id: voice.id.into(),
                name: voice.name(),
                language: voice.language().into(),
                quality: VoiceQuality::Default,
            })
            .collect())
    }

    fn speak(&self, text: &str, _: Option<&str>, _: f32) -> Result<Pcm, SpeechError> {
        self.0.speak(text)
    }
}

/// NeuTTS with all its own voices.
struct NeuttsVoices;

impl SpeechEngine for NeuttsVoices {
    fn voices(&self) -> Result<Vec<Voice>, SpeechError> {
        Ok(neutts::VOICES
            .iter()
            .map(|voice| Voice {
                id: voice.id.into(),
                name: voice.name.into(),
                language: voice.language.into(),
                quality: VoiceQuality::Default,
            })
            .collect())
    }

    fn speak(&self, text: &str, _: Option<&str>, _: f32) -> Result<Pcm, SpeechError> {
        Speaks::Never.speak(text)
    }
}

fn queue_runner() -> ImportRunner {
    let calls = std::sync::atomic::AtomicUsize::new(0);
    Arc::new(move |_, progress, _| {
        match calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => JobOutcome::Done(Transcription {
                text: "Let us start with the budget and then go through the hiring plan.".into(),
                language: "en".into(),
                segments: vec![EngineSegment {
                    start_ms: 0,
                    end_ms: 4_000,
                    text: "Let us start with the budget and then go through the hiring plan."
                        .into(),
                }],
                audio_ms: 4_000,
                decode_ms: 10,
            }),
            1 => JobOutcome::Failed(Failure {
                code: hushpen_core::error::IMPORT_UNSUPPORTED_CODEC.into(),
                detail: "Opus is not supported yet.".into(),
                reason: None,
            }),
            2 => {
                progress(length_report());
                JobOutcome::Cancelled
            }
            _ => {
                progress(length_report());
                progress(ImportProgress {
                    fraction: 0.4,
                    audio_ms: None,
                });
                // The scene is captured long before this ends.
                std::thread::sleep(std::time::Duration::from_secs(120));
                JobOutcome::Cancelled
            }
        }
    })
}

/// A model file that the app takes as downloaded and checked, so the Import view has no
/// "get a model" line: the right size, and the stamp a hash check leaves.
fn seed_model(storage: &Storage) {
    let entry = hushpen_core::catalog::embedded()
        .default_whisper()
        .expect("a default model");
    seed_speech(storage, entry);
}

/// The default speech model and Whisper Base, so the Models view shows the default and a
/// downloaded model that can be made the default.
fn seed_models(storage: &Storage) {
    seed_model(storage);
    let base = hushpen_core::catalog::embedded()
        .whisper
        .iter()
        .find(|entry| entry.id == "base-q5_1")
        .expect("Whisper Base in the catalog");
    seed_speech(storage, base);
    // AI cleanup on puts S1-mini under Active with the default speech model.
    for (key, value) in [
        ("cleanup.llm.enabled", json!(true)),
        ("cleanup.llm.modelId", json!("s1-mini")),
    ] {
        storage.settings.set(key, value).expect("store AI cleanup");
    }
}

fn seed_speech(storage: &Storage, entry: &hushpen_core::catalog::ModelEntry) {
    seed_files(&storage.data.whisper_models_dir(), entry);
}

/// The files of `entry` in `dir` at their full size with a stamp, so the model reads as ready.
fn seed_files(dir: &std::path::Path, entry: &hushpen_core::catalog::ModelEntry) {
    std::fs::create_dir_all(dir).expect("create the models folder");
    for file in &entry.files {
        let path = dir.join(&file.file);
        std::fs::File::create(&path)
            .and_then(|created| created.set_len(file.bytes))
            .expect("write the model file");
        hushpen_store::model_files::write_stamp(&path, &file.sha256).expect("stamp the model");
    }
}

fn focused(snapshot: &gpui_kit::base::test_support::ElementSnapshot) -> bool {
    panic::catch_unwind(AssertUnwindSafe(|| snapshot.focused()))
        .ok()
        .flatten()
        .unwrap_or(false)
}

fn nodes_of(window: &gpui_kit::Window) -> Vec<Node> {
    snapshots(window)
        .iter()
        .map(|snapshot| {
            let bounds = snapshot.bounds();
            Node {
                path: snapshot.path().iter().map(ToString::to_string).collect(),
                id: snapshot
                    .path()
                    .last()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                role: snapshot.role().map(|role| format!("{role:?}")),
                rect: Rect {
                    x: f32::from(bounds.origin.x),
                    y: f32::from(bounds.origin.y),
                    w: f32::from(bounds.size.width),
                    h: f32::from(bounds.size.height),
                },
                focused: focused(snapshot),
                checked: snapshot.checked(),
                visible: snapshot.visible(),
            }
        })
        .collect()
}

fn click(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_owned());
    cx.update_window(handle, move |_, window, cx| window.click(id, cx))
        .unwrap_or_else(|error| panic!("click: {error}"));
    cx.run_until_parked();
}

/// Turns the mouse wheel over the content pane; a negative `pixels` moves the page up.
fn scroll_by(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, pixels: f32) {
    scroll_in(cx, handle, "content.scroll", pixels);
}

/// Turns the mouse wheel over `area`.
fn scroll_in(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    area: &'static str,
    pixels: f32,
) {
    cx.update_window(handle, |_, window, cx| {
        window.scroll(area, ScrollDelta::Pixels(point(px(0.0), px(pixels))), cx)
    })
    .expect("scroll the page");
    cx.run_until_parked();
}

/// Opens Settings, then a page or a view from the list on General, like a user.
fn open_place(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, key: &str) {
    click(cx, handle, "sidebar.settings");
    click_scrolled(cx, handle, &format!("settings.list.{key}"));
}

/// Moves the pointer from the row it is on to the selected place of the sidebar, so no row looks
/// hovered.
fn rest_pointer(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.hover("sidebar.settings", cx))
        .expect("move the pointer");
    cx.run_until_parked();
}

/// Clicks the Settings search field and types `query`, like a user.
fn type_search(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, query: &str) {
    click_scrolled(cx, handle, "settings.search");
    cx.update_window(handle, |_, window, cx| window.input(query, cx))
        .expect("type the query");
    cx.run_until_parked();
}

/// Presses Tab until `id` has the focus, so the control shows keyboard focus.
fn tab_to(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_owned());
    for _ in 0..40 {
        cx.update_window(handle, |_, window, cx| window.press("tab", cx))
            .expect("press Tab");
        cx.run_until_parked();
        let reached = cx
            .update_window(handle, |_, window, _| {
                window
                    .try_find(id.clone())
                    .is_some_and(|found| focused(&found))
            })
            .expect("look for the focus");
        if reached {
            return;
        }
    }
    panic!("Tab never reached {id}");
}

/// Clicks `id`, scrolling the page first like the mouse wheel does.
fn click_scrolled(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, id: &str) {
    click_in(cx, handle, "content.scroll", id);
}

/// Clicks `id` in the scroll area `area`, scrolling to it first.
fn click_in(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    area: &'static str,
    id: &str,
) {
    scroll_in(cx, handle, area, 5_000.0);
    let id = SharedString::from(id.to_owned());
    for _ in 0..40 {
        let shown = cx
            .update_window(handle, |_, window, _| {
                // A control cut by the bottom of the area has its middle outside.
                let end = window.find(area).bounds().bottom();
                let end = end.min(window.viewport_size().height);
                window
                    .try_find(id.clone())
                    .is_some_and(|found| found.visible() && found.bounds().bottom() <= end)
            })
            .expect("look for the control");
        if shown {
            break;
        }
        scroll_in(cx, handle, area, -120.0);
    }
    click(cx, handle, &id);
}

/// One capture at a time: the scenes share one data folder, so the folder text in Storage and
/// About reads the same in every baseline.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The main window at its design size showing `scene` in `appearance`.
pub fn capture(scene: Scene, appearance: Appearance) -> Shot {
    let window = (space::WINDOW_WIDTH, space::WINDOW_HEIGHT);
    capture_at(scene, appearance, window)
}

/// The main window at `width` by `height` points showing `scene` in `appearance`.
pub fn capture_at(scene: Scene, appearance: Appearance, window: (f32, f32)) -> Shot {
    capture_scaled(scene, appearance, window, super::SCALE as f32)
}

/// The same on a screen with `scale` pixels per point.
pub fn capture_scaled(
    scene: Scene,
    appearance: Appearance,
    (width, height): (f32, f32),
    scale: f32,
) -> Shot {
    let _guard = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let data = pixel_data_dir("scene");
    let storage = Rc::new(
        storage::open(DataDir::open(data.join("data")).expect("open the data folder"))
            .expect("open the storage"),
    );
    let mac = matches!(scene, Scene::PermissionsChanged);
    hushpen_app::home::PIXEL_TODAY.store(SHOWCASE_TODAY, std::sync::atomic::Ordering::Relaxed);
    match scene {
        Scene::Home | Scene::HomeRecent => {
            seed_model(&storage);
            seed_showcase(&storage);
        }
        Scene::Onboarding(step) => storage
            .settings
            .set_internal("onboarding.step", json!(step.key()))
            .expect("store the step"),
        Scene::PermissionsChanged => {
            let settings = &storage.settings;
            settings
                .set_internal("onboarding.completed", json!(true))
                .expect("complete onboarding");
            settings
                .set_internal(
                    "permissions.lastGranted",
                    json!({"microphone": true, "accessibility": true, "inputMonitoring": true}),
                )
                .expect("store the earlier grants");
        }
        Scene::History | Scene::HistoryDetail | Scene::HistorySelect | Scene::HistoryClear => {
            seed_history(&storage);
        }
        Scene::HistoryRead | Scene::HistoryReadDetail => {
            seed_history(&storage);
            seed_read(&storage);
        }
        Scene::HistoryLearn => {
            seed_history(&storage);
            seed_suggestions(&storage);
        }
        Scene::Dictionary => seed_dictionary(&storage),
        Scene::Agents(_) => storage
            .settings
            .set(agents_page::ENABLED, json!(true))
            .expect("turn Agents on"),
        Scene::Notes | Scene::NoteDetail | Scene::MeetingDetail => seed_notes(&storage),
        Scene::ShortcutRecorder => {
            let settings = &storage.settings;
            settings
                .set("shortcut.command", json!("Ctrl+Alt+K"))
                .expect("store a changed shortcut");
            settings
                .set("shortcut.enabled", json!({"pasteLast": false}))
                .expect("turn a shortcut off");
        }
        Scene::Files(_) => seed_model(&storage),
        Scene::Talk(shot) => {
            seed_model(&storage);
            if shot == TalkShot::Recent {
                // The fixed date of the rows is old, and the audio of an old row goes at a start.
                storage
                    .settings
                    .set("history.audioRetention", json!("forever"))
                    .expect("keep the audio");
                seed_reads(&storage);
            }
            if shot.mixes() {
                seed_kokoro_mix(&storage);
            }
            if shot == TalkShot::Neutts {
                seed_neutts(&storage);
                seed_voices(&storage);
            }
        }
        Scene::Voices(shot) => {
            seed_model(&storage);
            seed_neutts(&storage);
            if shot == VoicesShot::List {
                seed_voices(&storage);
            }
        }
        Scene::Models
        | Scene::ModelsAccess
        | Scene::ModelsBottom
        | Scene::ModelsDetails
        | Scene::ModelsPacks
        | Scene::ModelsHead
        | Scene::ModelsSearch
        | Scene::ModelsNoMatch => seed_models(&storage),
        Scene::ModelsLongRecordings => {
            seed_models(&storage);
            let model = hushpen_core::catalog::embedded()
                .whisper(hushpen_core::catalog::SPEECH_DEFAULT)
                .expect("the model of the add-on in the catalog");
            seed_speech(&storage, model);
        }
        Scene::ModelsCleanupReady => {
            seed_models(&storage);
            let catalog = hushpen_core::catalog::embedded();
            let cleanup = catalog.llm("s1-mini").expect("S1-mini in the catalog");
            seed_files(&storage.data.llm_models_dir(), cleanup);
        }
        Scene::ModelsDevice => {
            seed_models(&storage);
            seed_devices(&storage);
            storage.remote.seed_health(device_health());
        }
        Scene::Devices
        | Scene::DevicesBottom
        | Scene::DevicesAdd(_)
        | Scene::DevicesDetail
        | Scene::DevicesKeep
        | Scene::DevicesShare => seed_devices(&storage),
        // Automatic names the CPU count, which differs between machines.
        Scene::Menu(_) => storage
            .settings
            .set("engine.threads", json!(4))
            .expect("store the thread count"),
        Scene::Settings(shot) => {
            storage
                .settings
                .set("engine.threads", json!(4))
                .expect("store the thread count");
            if shot == SettingsShot::BarOff {
                storage
                    .settings
                    .set("overlay.enabled", json!(false))
                    .expect("turn the bar off");
            }
            if matches!(
                shot,
                SettingsShot::Page(SettingsPage::ReadAloud)
                    | SettingsShot::Unfolded(SettingsPage::ReadAloud)
            ) {
                seed_kokoro_mix(&storage);
            }
        }
        Scene::CleanupProfile => {
            let settings = &storage.settings;
            settings
                .set("cleanup.profile", json!("notes"))
                .expect("store the profile");
            settings
                .set("cleanup.llm.enabled", json!(true))
                .expect("turn AI cleanup on");
            settings
                .set("cleanup.profileEdits", json!({"notes.styling": "casual"}))
                .expect("store an edit");
        }
        Scene::PromptQwen | Scene::PromptS1 => {
            let model = if matches!(scene, Scene::PromptS1) {
                "s1-mini"
            } else {
                "qwen3.5-2b"
            };
            storage
                .settings
                .set("cleanup.llm.modelId", json!(model))
                .expect("store the cleanup model");
        }
        Scene::EnhanceTune | Scene::EnhanceFind => {
            let settings = &storage.settings;
            settings
                .set("engine.threads", json!(4))
                .expect("store the thread count");
            settings
                .set("audio.enhance", json!("custom"))
                .expect("store the mode");
        }
        _ => {}
    }
    let mut cx = headless_in(appearance);
    let devices_entity: Rc<RefCell<Option<Entity<Devices>>>> = Rc::default();
    let devices_slot = Rc::clone(&devices_entity);
    let voices_entity: Rc<RefCell<Option<Entity<VoiceLibrary>>>> = Rc::default();
    let voices_slot = Rc::clone(&voices_entity);
    let handle = cx
        .open_window(size(px(width), px(height)), |window, cx| {
            window.set_scale_factor(scale);
            let shell = cx.new(|cx| Shell::new(window, cx));
            let mic = cx.new(|cx| Mic::new(Rc::clone(&storage), Arc::new(OneMicrophone), cx));
            mic.update(cx, |mic, cx| mic.refresh(cx));
            let models = cx.new(|cx| {
                Models::new(
                    Rc::clone(&storage),
                    hushpen_core::catalog::embedded(),
                    models::Machine {
                        opener: Rc::new(SystemOpener),
                        speakers: true,
                        long_recordings: matches!(scene, Scene::ModelsLongRecordings)
                            .then(|| Arc::new(hushpen_store::parakeet_encoder::start) as _),
                    },
                    models::production_transfer(Arc::clone(&storage.secrets)),
                    models::thread_spawner(),
                    None,
                    cx,
                )
            });
            models.update(cx, |models, cx| models.attach_search(window, cx));
            let engine = Engine::new(Arc::new(|_, _| JobOutcome::Cancelled), Rc::new(|| None));
            let controller = cx.new(|cx| {
                Controller::new(
                    Rc::clone(&storage),
                    mic.clone(),
                    models.clone(),
                    engine,
                    models::thread_spawner(),
                    monotonic_clock(),
                    cx,
                )
            });
            controller.update(cx, |controller, cx| {
                if mac || matches!(scene, Scene::Capabilities(Platform::Windows)) {
                    controller.attach_permissions(Arc::new(Revoked), cx);
                }
                controller.attach_keys(KeysStatus::Available, Rc::new(|_| {}));
                if scene.no_keys() {
                    controller.attach_keys(KeysStatus::Unavailable(denied()), Rc::new(|_| {}));
                }
                if matches!(scene, Scene::Capabilities(_)) {
                    controller.attach_keys(
                        KeysStatus::Unavailable(hushpen_platform::keys::Unavailable::new(
                            hushpen_platform::keys::Reason::Failed,
                            "Shortcuts are not working right now.",
                        )),
                        Rc::new(|_| {}),
                    );
                }
            });
            match scene {
                Scene::Onboarding(_) | Scene::PermissionsChanged | Scene::Capabilities(_) => {
                    let onboarding = cx.new(|cx| {
                        Onboarding::new(
                            OnboardingParts {
                                storage: Rc::clone(&storage),
                                mic,
                                models,
                                controller,
                                guide: Rc::new(QuietGuide),
                                platform: match scene {
                                    Scene::Capabilities(platform) => platform,
                                    _ if mac => Platform::Mac,
                                    _ => Platform::Linux,
                                },
                                session: if matches!(scene, Scene::Capabilities(Platform::Linux)) {
                                    Session::Wayland
                                } else {
                                    Session::X11
                                },
                            },
                            cx,
                        )
                    });
                    shell.update(cx, |shell, cx| shell.attach_onboarding(onboarding, cx));
                }
                Scene::Shell => {}
                _ => {
                    let dictation = cx.new(|cx| {
                        Dictation::new(Rc::clone(&storage), models.clone(), controller.clone(), cx)
                    });
                    let shortcuts =
                        cx.new(|cx| Shortcuts::new(Rc::clone(&storage), Platform::Linux, cx));
                    shortcuts.update(cx, |shortcuts, cx| {
                        let keys: Result<Rc<dyn KeyControl>, String> = if scene.no_keys() {
                            Err(denied().message)
                        } else {
                            Ok(Rc::new(QuietKeys))
                        };
                        shortcuts.attach_keys(keys, cx)
                    });
                    let settings = cx.new(|cx| {
                        Settings::new(
                            SettingsParts {
                                storage: Rc::clone(&storage),
                                mic: mic.clone(),
                                login: None,
                                default_data_dir: None,
                                restart: None,
                            },
                            cx,
                        )
                    });
                    if matches!(scene, Scene::Settings(_)) {
                        let permissions = cx.new(|cx| {
                            Onboarding::new(
                                OnboardingParts {
                                    storage: Rc::clone(&storage),
                                    mic: mic.clone(),
                                    models: models.clone(),
                                    controller: controller.clone(),
                                    guide: Rc::new(QuietGuide),
                                    platform: Platform::Linux,
                                    session: Session::X11,
                                },
                                cx,
                            )
                        });
                        settings.update(cx, |settings, cx| {
                            settings.attach_permissions(permissions, cx)
                        });
                    }
                    let updater = cx.new(|cx| {
                        Updater::new(
                            UpdaterParts {
                                storage: Rc::clone(&storage),
                                checker: Arc::new(NoFeed),
                                opener: Rc::new(SystemOpener),
                                installer: Arc::new(SystemInstaller::detect(
                                    storage.data.logs_dir(),
                                )),
                                quit: Rc::new(|cx| cx.quit()),
                                clock: wall_clock(),
                                current: Version::parse("2.0.0").expect("a version"),
                            },
                            cx,
                        )
                    });
                    let tuning = cx.new(|cx| {
                        Tuning::new(
                            EnhanceParts {
                                storage: Rc::clone(&storage),
                                mic: mic.clone(),
                                run: Arc::new(|_, _| JobOutcome::Cancelled),
                                spawn: models::thread_spawner(),
                            },
                            cx,
                        )
                    });
                    settings.update(cx, |settings, cx| {
                        settings.attach_updater(updater.clone(), cx);
                        settings.attach_search(window, cx);
                        settings.attach_tuning(tuning, cx);
                        if matches!(
                            scene,
                            Scene::CleanupProfile
                                | Scene::Menu(MenuShot::AiModel)
                                | Scene::Settings(_)
                                | Scene::PromptQwen
                                | Scene::PromptS1
                                | Scene::ModelsCleanupReady
                                | Scene::Home
                                | Scene::HomeRecent
                        ) {
                            settings.attach_ai(
                                hushpen_app::settings::AiParts {
                                    models: models.clone(),
                                    catalog: hushpen_core::catalog::embedded(),
                                    loading: Rc::new(|| false),
                                },
                                cx,
                            );
                        }
                    });
                    if matches!(scene, Scene::EndpointFailure) {
                        let form = cx.new(|cx| {
                            EndpointForm::new(
                                Rc::clone(&storage),
                                Arc::new(UreqTransport),
                                window,
                                cx,
                            )
                        });
                        settings.update(cx, |settings, cx| settings.attach_endpoint(form, cx));
                    }
                    // A fixed version, commit, and date, so a version bump or a new commit
                    // does not change the baselines.
                    let build = Build {
                        version: "1.0.0",
                        commit: Some("1a2b3c4"),
                        date: Some("2026-05-15"),
                    };
                    let about = cx.new(|cx| {
                        About::new(Rc::clone(&storage), Rc::new(SystemOpener), build, cx)
                    });
                    about.update(cx, |about, cx| {
                        about.attach_models(models.clone(), cx);
                        about.attach_updater(updater, cx);
                    });
                    let history = cx.new(|cx| {
                        History::new(Rc::clone(&storage), controller.clone(), window, cx)
                    });
                    let dictionary = cx.new(|cx| Dictionary::new(Rc::clone(&storage), window, cx));
                    let meetings = cx.new(|cx| {
                        Meetings::new(
                            MeetingParts {
                                storage: Rc::clone(&storage),
                                controller: controller.clone(),
                                models: models.clone(),
                                mic: mic.clone(),
                                record: Arc::new(|_| unreachable!("no scene records")),
                                run: queue_runner(),
                                spawn: models::thread_spawner(),
                                clock: Rc::new(|| 0),
                            },
                            cx,
                        )
                    });
                    let notes = cx.new(|cx| {
                        Notes::new(
                            Rc::clone(&storage),
                            controller.clone(),
                            meetings,
                            window,
                            cx,
                        )
                    });
                    let manual = matches!(
                        scene,
                        Scene::Files(_) | Scene::Talk(_) | Scene::Voices(_) | Scene::Agents(_)
                    );
                    let reads = manual
                        || matches!(
                            scene,
                            Scene::Settings(
                                SettingsShot::Page(SettingsPage::ReadAloud)
                                    | SettingsShot::Unfolded(SettingsPage::ReadAloud)
                            )
                        );
                    let read = reads.then(|| {
                        cx.new(|cx| {
                            ReadAloud::new(
                                ReadParts {
                                    storage: Rc::clone(&storage),
                                    kokoro: Arc::new(KokoroVoices(Speaks::of(scene))),
                                    phonon: Arc::new(KokoroVoices(Speaks::of(scene))),
                                    neutts: Arc::new(NeuttsVoices),
                                    spawn: models::thread_spawner(),
                                    silent: true,
                                },
                                window,
                                cx,
                            )
                        })
                    });
                    if let Some(read) = &read {
                        read.update(cx, |read, cx| read.follow_models(&models, cx));
                        settings.update(cx, |settings, cx| {
                            settings.attach_read_aloud(read.clone(), cx)
                        });
                    }
                    let files = manual.then(|| {
                        let import = cx.new(|cx| {
                            Import::new(
                                ImportParts {
                                    storage: Rc::clone(&storage),
                                    models: models.clone(),
                                    controller: controller.clone(),
                                    run: queue_runner(),
                                    spawn: models::thread_spawner(),
                                    // A still clock: the time left reads the same each run.
                                    clock: Rc::new(|| 0),
                                },
                                cx,
                            )
                        });
                        if matches!(scene, Scene::Files(FilesShot::Queue)) {
                            let folder = data.join("files");
                            std::fs::create_dir_all(&folder).expect("create the files folder");
                            let paths = QUEUE_FILES
                                .iter()
                                .map(|(name, bytes)| {
                                    let path = folder.join(name);
                                    std::fs::File::create(&path)
                                        .and_then(|file| file.set_len(*bytes))
                                        .expect("write a file");
                                    path
                                })
                                .collect();
                            import.update(cx, |import, cx| import.add_paths(paths, cx));
                        }
                        cx.new(|cx| Files::new(import, read.clone(), cx))
                    });
                    if let (Scene::Voices(_) | Scene::Talk(_), Some(read)) = (scene, &read) {
                        let voices = cx.new(|cx| {
                            VoiceLibrary::new(
                                VoiceParts {
                                    storage: Rc::clone(&storage),
                                    mic: Some(mic.clone()),
                                    models: models.clone(),
                                    read: read.clone(),
                                    hear: Arc::new(|_, _, _| JobOutcome::Cancelled),
                                    make: Arc::new(|_| unreachable!("no scene makes a voice")),
                                    spawn: models::thread_spawner(),
                                    silent: true,
                                },
                                window,
                                cx,
                            )
                        });
                        shell.update(cx, |shell, cx| shell.attach_voices(voices.clone(), cx));
                        *voices_slot.borrow_mut() = Some(voices);
                    }
                    if scene.on_devices() {
                        let devices = cx.new(|cx| Devices::new(Rc::clone(&storage), window, cx));
                        devices.update(cx, |devices, cx| devices.set_health(device_health(), cx));
                        devices.update(cx, |devices, _| {
                            devices.attach_transport(Arc::new(UreqTransport))
                        });
                        shell.update(cx, |shell, cx| shell.attach_devices(devices.clone(), cx));
                        *devices_slot.borrow_mut() = Some(devices);
                    }
                    shell.update(cx, |shell, cx| {
                        shell.attach_mic(mic, cx);
                        shell.attach_dictation(dictation, cx);
                        shell.attach_shortcuts(shortcuts, cx);
                        shell.attach_settings(settings, cx);
                        shell.attach_about(about, cx);
                        shell.attach_history(history, cx);
                        shell.attach_dictionary(dictionary, cx);
                        if let Scene::Agents(shot) = scene {
                            let server = Arc::new(Desk(shot));
                            let page =
                                cx.new(|cx| AgentsPage::new(Rc::clone(&storage), server, cx));
                            // The sidebar asks the setting whether the page has a row.
                            shell.attach_storage(Rc::clone(&storage), cx);
                            shell.attach_agents(page, cx);
                        }
                        shell.attach_notes(notes, cx);
                        // Retain coverage of saved data without exposing a Notes tab.
                        if matches!(scene, Scene::Notes | Scene::NotesEmpty | Scene::NoteDetail) {
                            shell.select(hushpen_app::views::View::Notes, cx);
                        }
                        if let Some(files) = files {
                            shell.attach_files(files, cx);
                        }
                        shell.attach_models(models, cx);
                    });
                }
            }
            cx.new(|cx| gpui_kit::base::Root::new(shell, window, cx))
        })
        .expect("open the headless window");
    let handle: gpui_kit::AnyWindowHandle = handle.into();
    // The microphone list is read on a thread and arrives through a channel.
    std::thread::sleep(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    drive(&mut cx, handle, scene);
    if let (Scene::DevicesAdd(shot), Some(devices)) = (scene, devices_entity.borrow().as_ref()) {
        stage_add_sheet(&mut cx, handle, devices, shot);
    }
    if let (Scene::DevicesDetail | Scene::DevicesKeep, Some(devices)) =
        (scene, devices_entity.borrow().as_ref())
    {
        stage_memory(&mut cx, devices, matches!(scene, Scene::DevicesKeep));
    }
    if let (Scene::DevicesShare, Some(devices)) = (scene, devices_entity.borrow().as_ref()) {
        stage_share(&mut cx, devices);
    }
    if let (Scene::Voices(VoicesShot::Filled), Some(voices)) =
        (scene, voices_entity.borrow().as_ref())
    {
        stage_voice(&mut cx, handle, voices, &data.join("take.wav"));
    }
    let image = cx.capture_screenshot(handle).expect("capture the window");
    let nodes = cx
        .update_window(handle, |_, window, _| nodes_of(window))
        .expect("read the elements");
    Shot { image, nodes }
}

/// Loads a six-second recording into the sheet of a new voice and types its words.
fn stage_voice(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    voices: &Entity<VoiceLibrary>,
    path: &std::path::Path,
) {
    let rate = neutts::SAMPLE_RATE as f32;
    let tone = |n: usize| 0.3 * (n as f32 * 220.0 * std::f32::consts::TAU / rate).sin();
    let clip = Clip {
        samples: (0..(6.0 * rate) as usize).map(tone).collect(),
        cut: false,
    };
    clip.write(path).expect("write the recording");
    cx.update_window(handle, |_, _, cx| {
        voices.update(cx, |voices, cx| voices.load_file(path.to_path_buf(), cx))
    })
    .expect("load the recording");
    // The file is read on a thread, and then a speech model that answers nothing.
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        if cx.update(|cx| voices.read(cx).clip().is_some() && !voices.read(cx).hearing()) {
            break;
        }
    }
    cx.update_window(handle, |_, _, cx| {
        voices.update(cx, |voices, cx| {
            voices.set_words(
                "I have lived in this town for ten years, and I still get lost.".into(),
                cx,
            )
        })
    })
    .expect("type the words");
    cx.run_until_parked();
}

/// What the Office server reports in memory. With `keep`, Load before you speak is on and the
/// speech load failed for memory; else speech is loaded and cleanup is not.
fn stage_memory(cx: &mut HeadlessAppContext, devices: &Entity<Devices>, keep: bool) {
    const GB: u64 = 1_000_000_000;
    let part = |file: &str, state, bytes, detail: Option<&str>| InMemory {
        file: Some(file.into()),
        state,
        bytes,
        need: if file.starts_with("s1") {
            8 * GB / 10
        } else {
            11 * GB / 10
        },
        detail: detail.map(str::to_owned),
        runs_on: None,
    };
    let speech = if keep {
        part(
            "nemotron-labs-unified-asr-0.6b-q8_0.gguf",
            MemoryState::Failed,
            0,
            Some("Office server has 0.6 GB free; it needs 1.1 GB"),
        )
    } else {
        part(
            "nemotron-labs-unified-asr-0.6b-q8_0.gguf",
            MemoryState::Loaded,
            11 * GB / 10,
            None,
        )
    };
    let status = HostStatus {
        speech,
        cleanup: part("s1-mini.gguf", MemoryState::NotLoaded, 0, None),
        keep,
        total: 8 * GB,
        available: if keep { 6 * GB / 10 } else { 4 * GB },
        gpus: vec![
            HostGpu {
                index: 0,
                name: "AMD Radeon RX 570 Series".into(),
                integrated: false,
            },
            HostGpu {
                index: 1,
                name: "AMD Radeon Vega 8 Graphics".into(),
                integrated: true,
            },
        ],
        run_on: RunOn::Gpu { index: 0 },
        threads: Some(4),
        cores: 8,
    };
    devices.update(cx, |devices, cx| {
        if keep {
            let _ = devices.unload("office", UnloadRule::KeepLoaded, cx);
        }
        devices.memory.status = Some(status);
        devices.memory.error = None;
        cx.notify();
    });
    cx.run_until_parked();
}

/// What the Office server answers for its Share sheet, with a key just made for Priya.
fn stage_share(cx: &mut HeadlessAppContext, devices: &Entity<Devices>) {
    devices.update(cx, |devices, cx| {
        devices.share.status = Some(ShareStatus {
            on: true,
            legacy_all: false,
            networks: Networks {
                home: true,
                tailscale: true,
            },
            urls: vec![
                "https://192.168.1.24:47322/hushpen-tls/example/v1".into(),
                "https://100.101.2.3:47322/hushpen-tls/example/v1".into(),
            ],
            people: vec!["Brother".into(), "Priya".into()],
            new_key: None,
        });
        devices.share.new_key = Some((
            "Priya".into(),
            "hp-3f9c27a1d0b84e6f5a2c9d1e7b30f84c6a5d2e91b7c0f3a8".into(),
        ));
        devices.share.pending = false;
        devices.share.error = None;
        cx.notify();
    });
    cx.run_until_parked();
}

fn pick_neutts(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle) {
    click(cx, handle, "read.model");
    click(cx, handle, "read.model.option.neutts");
}

/// Drags a file over the middle of the window and holds it there.
fn drag_over(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, file: &str) {
    let event = FileDropEvent::Entered {
        position: point(
            px(space::WINDOW_WIDTH / 2.0),
            px(space::WINDOW_HEIGHT / 2.0),
        ),
        paths: ExternalPaths(vec![std::path::PathBuf::from(file)].into()),
    };
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(event.to_platform_input(), cx);
        window.refresh();
    })
    .expect("drag a file over the window");
    cx.run_until_parked();
}

/// Talk back in the state of `shot`.
fn talk(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, shot: TalkShot) {
    click(cx, handle, "sidebar.talkback");
    if !matches!(shot, TalkShot::Empty | TalkShot::Recent | TalkShot::NoModel) {
        click(cx, handle, "read.text");
        // The text area lets go of the focus, so the baseline shows it at rest.
        cx.update_window(handle, |_, window, cx| {
            window.input(READ_TEXT, cx);
            window.blur(cx);
        })
        .expect("type the text");
        cx.run_until_parked();
    }
    match shot {
        TalkShot::Empty | TalkShot::Recent | TalkShot::NoModel => {}
        TalkShot::Reading => {
            click(cx, handle, "read.play");
            // The sound is made on a thread of its own.
            std::thread::sleep(std::time::Duration::from_millis(500));
            cx.run_until_parked();
            // A silent player stands where it is put: the middle of the read.
            click(cx, handle, "read.seek");
            cx.update_window(handle, |_, window, cx| window.hover("read.reader", cx))
                .expect("move the pointer");
            cx.run_until_parked();
        }
        TalkShot::Starting => click(cx, handle, "read.play"),
        TalkShot::Models => click(cx, handle, "read.model"),
        TalkShot::Mix => {
            click_in(cx, handle, "read.voice.scroll", "read.advanced.toggle");
            scroll_in(cx, handle, "read.voice.scroll", -5_000.0);
        }
        TalkShot::MixMenu => {
            click_in(cx, handle, "read.voice.scroll", "read.advanced.toggle");
            click_in(
                cx,
                handle,
                "read.voice.scroll",
                "settings.readAloud.blend.0",
            );
            // The menu focuses its search field as it opens.
            cx.update_window(handle, |_, window, cx| window.input("@female >=c+", cx))
                .expect("type the search");
            cx.run_until_parked();
        }
        TalkShot::Neutts => pick_neutts(cx, handle),
        TalkShot::Drop => drag_over(cx, handle, "/Talks/My voice.m4a"),
    }
}

/// Opens the view of `scene` and does what it shows.
fn drive(cx: &mut HeadlessAppContext, handle: gpui_kit::AnyWindowHandle, scene: Scene) {
    match scene {
        Scene::Shell => click(cx, handle, "sidebar.history"),
        Scene::Home
        | Scene::HomeEmpty
        | Scene::HomeBlocked
        | Scene::Onboarding(_)
        | Scene::Capabilities(_) => {}
        Scene::HomeRecent => scroll_by(cx, handle, -5_000.0),
        Scene::PermissionsChanged => {
            // A stored grant that reads missing counts as lost only after the start reads
            // settle for 2 s on a timer; the repair page opens then. The headless executor
            // runs on a fake clock, so a sleep never fires that timer.
            for _ in 0..50 {
                cx.advance_clock(hushpen_core::permission::SETTLE_EVERY);
                cx.run_until_parked();
                let repair = cx
                    .update_window(handle, |_, window, _| {
                        window
                            .try_find(SharedString::from("onboarding.page"))
                            .is_some()
                    })
                    .expect("look for the repair page");
                if repair {
                    break;
                }
            }
        }
        Scene::History => click(cx, handle, "sidebar.history"),
        Scene::HistoryDetail => {
            click(cx, handle, "sidebar.history");
            click(cx, handle, "history.row.0");
        }
        Scene::HistorySelect => {
            click(cx, handle, "sidebar.history");
            click(cx, handle, "history.select");
            click(cx, handle, "history.row.1");
        }
        Scene::HistoryClear => {
            click(cx, handle, "sidebar.history");
            click(cx, handle, "history.clear");
        }
        Scene::HistoryRead | Scene::HistoryLearn => click(cx, handle, "sidebar.history"),
        Scene::HistoryReadDetail => {
            click(cx, handle, "sidebar.history");
            click(cx, handle, "history.row.0");
        }
        Scene::Dictionary => click(cx, handle, "sidebar.dictionary"),
        Scene::Notes | Scene::NotesEmpty => {}
        Scene::NoteDetail => {
            click(cx, handle, "notes.row.1");
        }
        Scene::MeetingDetail => {
            click(cx, handle, "sidebar.history");
            click(cx, handle, "history.row.0");
        }
        // Manual has no sidebar row: it opens from the Transcribe tab.
        Scene::Files(FilesShot::Empty) => click(cx, handle, "files.mode.transcribe"),
        Scene::Files(FilesShot::DragOver) => {
            click(cx, handle, "files.mode.transcribe");
            drag_over(cx, handle, "/Talks/Keynote.mp4");
        }
        Scene::Talk(shot) => talk(cx, handle, shot),
        Scene::Agents(shot) => {
            click(cx, handle, "sidebar.agents");
            match shot {
                AgentsShot::Found => click(cx, handle, "agents.test"),
                AgentsShot::Quiet => click(cx, handle, "agents.part.history"),
                AgentsShot::NoVoice => click(cx, handle, "agents.part.speak"),
                AgentsShot::All => click(cx, handle, "agents.recent.all"),
                AgentsShot::Low => scroll_by(cx, handle, -5_000.0),
            }
            cx.run_until_parked();
        }
        Scene::Files(FilesShot::Queue) => {
            click(cx, handle, "files.mode.transcribe");
            // The jobs run on threads and report through a channel: wait for the third file
            // to end, then give the running one time to report its 40%.
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                cx.run_until_parked();
                let ready = cx
                    .update_window(handle, |_, window, _| {
                        window
                            .try_find(SharedString::from("import.remove.2"))
                            .is_some()
                    })
                    .expect("look for the third line");
                if ready {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            cx.run_until_parked();
            // The queue sits under the drop zone and the options.
            scroll_by(cx, handle, -5_000.0);
        }
        Scene::Voices(_) => {
            click(cx, handle, "sidebar.talkback");
            pick_neutts(cx, handle);
            click_in(cx, handle, "read.voice.scroll", "read.own");
        }
        Scene::ModelsAccess => {
            open_place(cx, handle, "models");
            let index = hushpen_core::catalog::embedded()
                .models()
                .position(|entry| entry.id == neutts::MODEL_ID)
                .expect("NeuTTS in the catalog");
            click_scrolled(cx, handle, &format!("models.download.{index}"));
        }
        Scene::Models | Scene::ModelsCleanupReady => {
            open_place(cx, handle, "models");
            rest_pointer(cx, handle);
        }
        Scene::ModelsLongRecordings => {
            open_place(cx, handle, "models");
            scroll_by(cx, handle, -300.0);
            rest_pointer(cx, handle);
        }
        Scene::ModelsBottom => {
            open_place(cx, handle, "models");
            scroll_by(cx, handle, -5_000.0);
        }
        Scene::ModelsPacks => {
            open_place(cx, handle, "models");
            click_scrolled(cx, handle, "models.packs");
        }
        Scene::ModelsHead => {
            // As far as the page goes with the questions out of sight and the head pinned.
            open_place(cx, handle, "models");
            scroll_by(cx, handle, -700.0);
            rest_pointer(cx, handle);
        }
        Scene::ModelsDetails => {
            open_place(cx, handle, "models");
            let index = hushpen_core::catalog::embedded()
                .whisper
                .iter()
                .position(|entry| entry.default)
                .expect("a default speech model");
            // The packs share one row, and the sheet of a pack opens over theirs.
            click_scrolled(cx, handle, "models.packs");
            click(cx, handle, &format!("models.pack.row.{index}"));
        }
        Scene::ModelsSearch | Scene::ModelsNoMatch => {
            open_place(cx, handle, "models");
            click(cx, handle, "models.search");
            let query = if matches!(scene, Scene::ModelsSearch) {
                "fast"
            } else {
                "zebra"
            };
            cx.update_window(handle, |_, window, cx| window.input(query, cx))
                .expect("type the query");
            cx.run_until_parked();
        }
        Scene::Menu(MenuShot::AiModel) => {
            open_place(cx, handle, "cleanup");
            click_scrolled(cx, handle, "settings.cleanup.aiModel");
        }
        Scene::Menu(shot) => {
            open_place(cx, handle, "dictation");
            click(cx, handle, "home.language");
            // The search field of the open menu already has the focus.
            let query = match shot {
                MenuShot::Open | MenuShot::AiModel => None,
                MenuShot::Query => Some("ch"),
                MenuShot::NoMatch => Some("zebra"),
            };
            if let Some(query) = query {
                cx.update_window(handle, |_, window, cx| window.input(query, cx))
                    .expect("type the query");
                cx.run_until_parked();
            }
        }
        Scene::About | Scene::AboutBottom | Scene::AboutChecked | Scene::FocusButton => {
            open_place(cx, handle, "app");
            click_scrolled(cx, handle, "settings.app.about");
            match scene {
                Scene::AboutBottom => scroll_by(cx, handle, -5_000.0),
                Scene::AboutChecked => click(cx, handle, "about.checkForUpdates"),
                Scene::FocusButton => tab_to(cx, handle, "about.checkForUpdates"),
                _ => {}
            }
        }
        Scene::FocusSwitch => {
            open_place(cx, handle, "app");
            tab_to(cx, handle, "settings.general.launchAtLogin");
        }
        Scene::Settings(shot) => match shot {
            SettingsShot::Page(SettingsPage::General) => click(cx, handle, "sidebar.settings"),
            SettingsShot::Page(page) => open_place(cx, handle, page.key()),
            SettingsShot::Unfolded(SettingsPage::General) => click(cx, handle, "sidebar.settings"),
            SettingsShot::Unfolded(page) => {
                open_place(cx, handle, page.key());
                let toggle = format!("settings.{}.more.toggle", page.key());
                let found = cx.update_window(handle, |_, window, _| {
                    window
                        .try_find(SharedString::from(toggle.clone()))
                        .is_some()
                });
                if found.expect("look for the fold") {
                    click_scrolled(cx, handle, &toggle);
                }
            }
            SettingsShot::Bottom => {
                click(cx, handle, "sidebar.settings");
                scroll_by(cx, handle, -5_000.0);
            }
            SettingsShot::Search | SettingsShot::NoMatch => {
                click(cx, handle, "sidebar.settings");
                let query = if shot == SettingsShot::Search {
                    "audio"
                } else {
                    "zebra"
                };
                type_search(cx, handle, query);
                scroll_by(cx, handle, -5_000.0);
            }
            SettingsShot::SearchOnPage => {
                open_place(cx, handle, "shortcuts");
                type_search(cx, handle, "audio");
            }
            SettingsShot::BarOff => open_place(cx, handle, "dictation"),
            SettingsShot::Blocked => click(cx, handle, "sidebar.settings"),
            SettingsShot::KeysBlocked => open_place(cx, handle, "shortcuts"),
        },
        Scene::ShortcutRecorder => {
            open_place(cx, handle, "shortcuts");
            click_scrolled(cx, handle, "settings.shortcut.hold");
        }
        Scene::EnhanceTune => {
            open_place(cx, handle, "sound");
            click_scrolled(cx, handle, "settings.audio.enhance.adjust");
        }
        Scene::EnhanceFind => {
            open_place(cx, handle, "sound");
            click_scrolled(cx, handle, "settings.audio.enhance.adjust");
            click(cx, handle, "enhance.find");
        }
        Scene::CleanupProfile => open_place(cx, handle, "cleanup"),
        Scene::PromptQwen | Scene::PromptS1 => {
            // Auto has no prompt of its own to show.
            open_place(cx, handle, "cleanup");
            click_scrolled(cx, handle, "settings.cleanup.card.general.use");
            click_scrolled(cx, handle, "settings.cleanup.prompt");
        }
        Scene::DictionaryPreview => {
            click(cx, handle, "sidebar.dictionary");
            click(cx, handle, "dictionary.pack.tech-terms.preview");
        }
        Scene::Devices => open_place(cx, handle, "devices"),
        Scene::DevicesBottom => {
            open_place(cx, handle, "devices");
            scroll_by(cx, handle, -5_000.0);
        }
        Scene::DevicesAdd(_) => {
            open_place(cx, handle, "devices");
            click_scrolled(cx, handle, "devices.add");
        }
        Scene::DevicesDetail | Scene::DevicesKeep => {
            open_place(cx, handle, "devices");
            click_scrolled(cx, handle, "devices.device.office.info");
        }
        Scene::DevicesShare => {
            open_place(cx, handle, "devices");
            click_scrolled(cx, handle, "devices.device.office.info");
            click(cx, handle, "devices.share");
        }
        Scene::ModelsDevice => {
            open_place(cx, handle, "models");
            click(cx, handle, "models.device");
        }
        Scene::EndpointFailure => {
            // The endpoint form lives under the servers on Devices.
            open_place(cx, handle, "devices");
            for step in [
                "settings.cleanup.provider",
                "settings.cleanup.provider.option.endpoint",
            ] {
                click_scrolled(cx, handle, step);
            }
            let other_computer = format!("http://{}:11434/v1", "10.0.0.2");
            click_scrolled(cx, handle, "settings.cleanup.endpointUrl");
            cx.update_window(handle, |_, window, cx| window.input(&other_computer, cx))
                .expect("type the address");
            cx.run_until_parked();
            // The test button shares its row with the status, so the failure shows in place.
            click_scrolled(cx, handle, "settings.cleanup.endpointTest");
            std::thread::sleep(std::time::Duration::from_millis(300));
            cx.run_until_parked();
        }
    }
}
