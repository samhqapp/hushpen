//! The app window: sidebar, toolbar, window controls (drawn on Linux only), and the active view.

use crate::about::{self, About};
use crate::agents_page::{self, AgentsPage};
use crate::controller::Phase;
use crate::devices::Devices;
use crate::dictation::{self, Dictation};
use crate::dictionary::{self, Dictionary};
use crate::files::{self, Files};
use crate::flow_bar::FlowBar;
use crate::history::{self, History, HistoryRequest};
use crate::home::{self, Home, HomeRequest};
use crate::hook;
use crate::import::ImportRequest;
use crate::mic::Mic;
use crate::models::{self, Models};
use crate::motion;
use crate::notes::{self, Notes};
use crate::onboarding::{self, Onboarding};
use crate::read_aloud::{self, ReadAloud, ReadRequest};
use crate::settings::{self, Settings};
use crate::shortcuts::Shortcuts;
use crate::storage::Storage;
use crate::theme::{self, BODY, Palette, StyledType, TOOLBAR_TITLE, chrome, radius, size, space};
use crate::ui;
use crate::updater::{self, Updater};
use crate::views::View;
use crate::voices::VoiceLibrary;
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, DragMoveEvent, Entity, ExternalPaths,
    FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Point, Render, Role, ScrollHandle, StatefulInteractiveElement,
    Styled, Window, div, px, svg,
};
use serde_json::json;
use std::path::PathBuf;
use std::rc::Rc;

/// The view the window showed last, so the next start opens on it.
pub const LAST_VIEW: &str = "ui.lastView";

pub struct Shell {
    active: View,
    /// Holds focus at start. Key bindings only run along the path to a
    /// focused element, so without it the first Tab would reach no handler.
    shell_focus: FocusHandle,
    nav_focus: Vec<FocusHandle>,
    /// The Home | Transcribe tabs of the title bar.
    tab_focus: FocusHandle,
    home: Option<Entity<Home>>,
    mic: Option<Entity<Mic>>,
    models: Option<Entity<Models>>,
    pub(crate) devices: Option<Entity<Devices>>,
    /// Sync of notes and history, whose section closes the Devices page.
    sync: Option<Entity<crate::sync::Sync>>,
    dictation: Option<Entity<Dictation>>,
    /// The shell owns the bar: its pop-up window and the tray actions hold it weakly, so
    /// without this handle the bar would be released at the end of start-up.
    flow_bar: Option<Entity<FlowBar>>,
    dictionary: Option<Entity<Dictionary>>,
    agents: Option<Entity<AgentsPage>>,
    notes: Option<Entity<Notes>>,
    /// The open meeting came from History, so closing it goes back there.
    meeting_from_history: bool,
    history: Option<Entity<History>>,
    files: Option<Entity<Files>>,
    voices: Option<Entity<VoiceLibrary>>,
    shortcuts: Option<Entity<Shortcuts>>,
    settings: Option<Entity<Settings>>,
    about: Option<Entity<About>>,
    updater: Option<Entity<Updater>>,
    /// While it is active, the window shows onboarding instead of the sidebar and the views.
    onboarding: Option<Entity<Onboarding>>,
    /// Onboarding was on screen in the last frame.
    onboarding_shown: bool,
    /// The scroll position of the content pane. The History list reads it to draw only the
    /// rows near the screen and to see when its end shows.
    content_scroll: ScrollHandle,
    edge_pull: motion::EdgePull,
    /// The files that are dragged over the window.
    dragged: Vec<PathBuf>,
    /// The palette of the last frame, for the test hook and for tests.
    rendered: theme::Appearance,
    /// Where the picked view is saved. Without it nothing is saved.
    storage: Option<Rc<Storage>>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shell = Self {
            active: View::Home,
            shell_focus: cx.focus_handle(),
            nav_focus: View::ALL
                .iter()
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            tab_focus: cx.focus_handle().tab_stop(true),
            home: None,
            mic: None,
            models: None,
            devices: None,
            sync: None,
            dictation: None,
            flow_bar: None,
            dictionary: None,
            agents: None,
            notes: None,
            meeting_from_history: false,
            history: None,
            files: None,
            voices: None,
            shortcuts: None,
            settings: None,
            about: None,
            updater: None,
            onboarding: None,
            onboarding_shown: false,
            content_scroll: ScrollHandle::new(),
            edge_pull: motion::EdgePull::default(),
            dragged: Vec::new(),
            rendered: theme::Appearance::Dark,
            storage: None,
        };
        shell.adopt(window, cx);
        shell
    }

    /// Ties the shell to a window: the first one, or the one Wayland opens again after a close.
    pub fn adopt(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.shell_focus, cx);
        // A focused control that leaves the frame, such as a row a search hides, would take the
        // keys with it: they would reach no handler until the next click.
        cx.on_focus_lost(window, |shell, window, cx| {
            window.focus(&shell.shell_focus, cx)
        })
        .detach();
        // A sleeping flow bar loop reads settings and the pointer again while the app is in use.
        cx.observe_window_activation(window, |_, _, cx| crate::flow_bar::wake(cx))
            .detach();
        // The Kit root does not exist yet: it wraps this view once it is built.
        window.defer(cx, crate::window_chrome::apply_look);
    }

    /// Opens the view that was open at the last quit and saves each view picked from now on.
    /// Settings always opens on General, also when the last view was one that opens from it.
    /// Onboarding, while it runs, still covers the view.
    pub fn attach_storage(&mut self, storage: Rc<Storage>, cx: &mut Context<Self>) {
        let saved = storage
            .settings
            .get(LAST_VIEW)
            .and_then(|value| value.as_str().and_then(View::from_key))
            // Notes has no list to show and no open meeting after a start.
            .filter(|view| *view != View::Notes);
        // First, because Agents opens only while its switch is on.
        self.storage = Some(Rc::clone(&storage));
        if let Some(view) = saved {
            let settings = view.in_settings();
            self.select(if settings { View::Settings } else { view }, cx);
        }
    }

    /// The appearance the window was last drawn with.
    pub fn rendered_appearance(&self) -> theme::Appearance {
        self.rendered
    }

    /// Shows the shortcut recorder in the Settings view and repaints when it changes.
    pub fn attach_shortcuts(&mut self, shortcuts: Entity<Shortcuts>, cx: &mut Context<Self>) {
        cx.observe(&shortcuts, |_, _, cx| cx.notify()).detach();
        self.shortcuts = Some(shortcuts);
        cx.notify();
    }

    /// Shows the Settings view and repaints when it changes.
    pub fn attach_settings(&mut self, settings: Entity<Settings>, cx: &mut Context<Self>) {
        cx.subscribe(&settings, |shell, _, view: &View, cx| {
            shell.select(*view, cx)
        })
        .detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        let scroll = self.content_scroll.clone();
        settings.update(cx, |settings, _| settings.use_scroll(scroll));
        self.settings = Some(settings);
        cx.notify();
    }

    /// Shows the About view and repaints when it changes.
    pub fn attach_about(&mut self, about: Entity<About>, cx: &mut Context<Self>) {
        cx.observe(&about, |_, _, cx| cx.notify()).detach();
        self.about = Some(about);
        cx.notify();
    }

    /// The About state, for the About window.
    pub fn about(&self) -> Option<Entity<About>> {
        self.about.clone()
    }

    /// Shows the update banner above every view while a version waits for the person.
    pub fn attach_updater(&mut self, updater: Entity<Updater>, cx: &mut Context<Self>) {
        cx.observe(&updater, |_, _, cx| cx.notify()).detach();
        self.updater = Some(updater);
        cx.notify();
    }

    /// Shows onboarding in place of the normal window while it is active.
    pub fn attach_onboarding(&mut self, onboarding: Entity<Onboarding>, cx: &mut Context<Self>) {
        cx.observe(&onboarding, |_, _, cx| cx.notify()).detach();
        self.onboarding = Some(onboarding);
        cx.notify();
    }

    /// Shows the Agents page and repaints when it changes.
    pub fn attach_agents(&mut self, agents: Entity<AgentsPage>, cx: &mut Context<Self>) {
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        self.agents = Some(agents);
        cx.notify();
    }

    /// The rows of the sidebar now. Agents is one of them only while its switch is on.
    fn rows(&self) -> Vec<View> {
        let agents = self.storage.as_deref().is_some_and(agents_page::enabled);
        let rows = View::SIDEBAR.into_iter();
        rows.filter(|view| *view != View::Agents || agents)
            .collect()
    }

    /// Shows the personal dictionary in the Dictionary view and repaints when it changes.
    pub fn attach_dictionary(&mut self, dictionary: Entity<Dictionary>, cx: &mut Context<Self>) {
        cx.observe(&dictionary, |_, _, cx| cx.notify()).detach();
        self.dictionary = Some(dictionary);
        cx.notify();
    }

    /// Shows a meeting opened from History and repaints when it changes. Closing or deleting it
    /// returns to History, never to the hidden list of notes.
    pub fn attach_notes(&mut self, notes: Entity<Notes>, cx: &mut Context<Self>) {
        cx.observe(&notes, |shell, notes, cx| {
            if shell.meeting_from_history && notes.read(cx).open().is_none() {
                shell.meeting_from_history = false;
                if shell.active == View::Notes {
                    shell.select(View::History, cx);
                }
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&notes, |shell, _, _: &notes::OpenModels, cx| {
            shell.select(View::Models, cx)
        })
        .detach();
        self.notes = Some(notes);
        cx.notify();
    }

    /// Shows the transcript history in the History view and repaints when it changes. Read
    /// aloud again opens Read aloud on the text.
    pub fn attach_history(&mut self, history: Entity<History>, cx: &mut Context<Self>) {
        cx.observe(&history, |_, _, cx| cx.notify()).detach();
        cx.subscribe(
            &history,
            |shell, _, request: &HistoryRequest, cx| match request {
                HistoryRequest::ReadAloud(text) => shell.read_again(text, cx),
                HistoryRequest::OpenMeeting(id) => {
                    if let Some(notes) = shell.notes.clone() {
                        let (id, shell) = (id.clone(), cx.entity());
                        cx.defer(move |cx| {
                            Notes::from_history(&notes, &id, cx);
                            // A meeting that is gone leaves History on screen.
                            if notes.read(cx).open().is_some() {
                                shell.update(cx, |shell, cx| {
                                    shell.meeting_from_history = true;
                                    shell.select(View::Notes, cx);
                                });
                            }
                        });
                    }
                }
            },
        )
        .detach();
        let home = cx.new(|cx| Home::new(history.clone(), cx));
        cx.subscribe(&home, |shell, _, request: &HomeRequest, cx| match request {
            HomeRequest::ShowHistory => shell.select(View::History, cx),
            HomeRequest::Open(id) => shell.show_in_history(id, cx),
        })
        .detach();
        self.home = Some(home);
        self.history = Some(history);
        cx.notify();
    }

    /// A tab of the title bar on Home: `home` or `transcribe`.
    pub fn open_tab(&mut self, key: &str, cx: &mut Context<Self>) {
        let view = if key == "transcribe" {
            View::Manual
        } else {
            View::Home
        };
        self.select(view, cx);
    }

    /// Shows the Manual view and Talk back, and repaints when they change. Show in History opens History on its
    /// row; Download in Models opens Models.
    pub fn attach_files(&mut self, files: Entity<Files>, cx: &mut Context<Self>) {
        cx.observe(&files, |_, _, cx| cx.notify()).detach();
        let (import, read) = {
            let view = files.read(cx);
            (view.import().clone(), view.read_aloud().cloned())
        };
        cx.subscribe(
            &import,
            |shell, _, request: &ImportRequest, cx| match request {
                ImportRequest::ShowInHistory(id) => shell.show_in_history(id, cx),
                ImportRequest::OpenModels => shell.select(View::Models, cx),
            },
        )
        .detach();
        if let Some(read) = read {
            cx.subscribe(&read, |shell, _, request: &ReadRequest, cx| match request {
                ReadRequest::OpenModels => shell.select(View::Models, cx),
                ReadRequest::OpenVoices => shell.open_voices(cx),
                ReadRequest::Saved => shell.history_changed(cx),
            })
            .detach();
        }
        self.files = Some(files);
        cx.notify();
    }

    /// Shows the voices the user made over Talk back and over Settings.
    pub fn attach_voices(&mut self, voices: Entity<VoiceLibrary>, cx: &mut Context<Self>) {
        cx.observe(&voices, |_, _, cx| cx.notify()).detach();
        self.voices = Some(voices);
    }

    fn open_voices(&mut self, cx: &mut Context<Self>) {
        let back = self
            .read_aloud(cx)
            .map(|read| read.read(cx).focus.own.clone());
        if let Some(voices) = &self.voices {
            voices.update(cx, |voices, cx| voices.open(back, cx));
        }
    }

    /// Talk back, when the window gave it a text area.
    fn read_aloud(&self, cx: &App) -> Option<Entity<ReadAloud>> {
        self.files.as_ref()?.read(cx).read_aloud().cloned()
    }

    fn show_in_history(&mut self, id: &str, cx: &mut Context<Self>) {
        self.select(View::History, cx);
        if let Some(history) = &self.history {
            history.update(cx, |history, cx| {
                if let Err(why) = history.open(id, cx) {
                    log::info!("the import row did not open in History: {why}");
                }
            });
        }
    }

    /// A read went into the history outside the controller, so History reads its list again.
    fn history_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(history) = &self.history {
            let controller = history.read(cx).controller().clone();
            controller.update(cx, |controller, cx| controller.history_changed(cx));
        }
    }

    /// Read aloud again in History: the text goes in Talk back and plays there.
    fn read_again(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(files) = self.files.clone() else {
            return;
        };
        self.select(View::TalkBack, cx);
        let text = text.to_owned();
        // As with a drop, the press runs inside the window's own update, which Talk back
        // needs to fill its text area.
        cx.defer(move |cx| files.update(cx, |files, cx| files.read_text(&text, cx)));
    }

    /// Files dropped anywhere on the window open the view that takes them. A sound dropped while a
    /// voice is being made is the recording of that voice.
    fn dropped(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        self.dragged.clear();
        cx.notify();
        let paths = paths.paths().to_vec();
        if self.making_a_voice(cx)
            && let Some(sound) = files::drop::Load::of(&paths).one_sound()
        {
            self.voice_from(sound.to_owned(), cx);
            return;
        }
        let Some(files) = self.files.clone().filter(|_| !paths.is_empty()) else {
            return;
        };
        self.select(files.read(cx).view_of(&paths), cx);
        // The drop runs inside the window's own update, so Talk back could not reach the
        // window to fill its text area until that ends.
        cx.defer(move |cx| files.update(cx, |files, cx| files.drop_paths(paths, cx)));
    }

    /// The sheet that makes a voice is open.
    fn making_a_voice(&self, cx: &App) -> bool {
        let voices = self.voices.as_ref().map(|voices| voices.read(cx));
        voices.and_then(VoiceLibrary::page) == Some(crate::voices::Page::Add)
    }

    /// Opens the sheet that makes a voice, with `path` as the recording.
    fn voice_from(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.dragged.clear();
        cx.notify();
        let back = self
            .read_aloud(cx)
            .map(|read| read.read(cx).focus.own.clone());
        let Some(voices) = self.voices.clone() else {
            return;
        };
        let open = self.making_a_voice(cx);
        // As with other drops, the sheet needs the window, which is busy until this ends.
        cx.defer(move |cx| {
            voices.update(cx, |voices, cx| {
                if !open {
                    voices.open(back, cx);
                    voices.turn_to(crate::voices::Page::Add, cx);
                }
                voices.load_file(path, cx);
            })
        });
    }

    /// Keeps the files of a drag, for the drop area to say what a drop does.
    fn drag_moved(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.dragged != paths {
            self.dragged = paths.to_vec();
            cx.notify();
        }
    }

    /// The drop area over the page while files are dragged over the window.
    fn drop_area(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        // A drag that left the window or ended sends no last move.
        if !cx.has_active_drag() {
            self.dragged.clear();
        }
        if self.dragged.is_empty() {
            return None;
        }
        // Over the voices of Talk back a sound can also become a voice.
        let on_voice = self.active == View::TalkBack && self.voices.is_some();
        let voice = on_voice.then(|| {
            let shell = cx.entity();
            let take: files::drop::OnVoice =
                Box::new(move |path, cx| shell.update(cx, |shell, cx| shell.voice_from(path, cx)));
            (read_aloud::page::side_width(window), take)
        });
        Some(files::drop::area(&self.dragged, voice, window, cx))
    }

    /// Keeps the flow bar alive for the app's lifetime. The bar paints in its own window, so
    /// the shell only owns the handle and does not observe or render it.
    pub fn attach_flow_bar(&mut self, flow_bar: Entity<FlowBar>) {
        self.flow_bar = Some(flow_bar);
    }

    /// Shows dictation on Home and repaints when it changes.
    pub fn attach_dictation(&mut self, dictation: Entity<Dictation>, cx: &mut Context<Self>) {
        cx.observe(&dictation, |_, _, cx| cx.notify()).detach();
        self.dictation = Some(dictation);
        cx.notify();
    }

    /// Shows the model library in the Models view and repaints when it changes.
    pub fn attach_models(&mut self, models: Entity<Models>, cx: &mut Context<Self>) {
        cx.observe(&models, |_, _, cx| cx.notify()).detach();
        cx.subscribe(
            &models,
            |shell, _, intent: &models::ModelsIntent, cx| match intent {
                models::ModelsIntent::AddDevice => {
                    shell.select(View::Devices, cx);
                    if let Some(devices) = shell.devices.clone() {
                        devices.update(cx, |devices, cx| devices.open_add(cx));
                    }
                }
                models::ModelsIntent::OpenDevices(device) => {
                    shell.select(View::Devices, cx);
                    if let (Some(devices), Some(id)) = (&shell.devices, device) {
                        devices.update(cx, |devices, cx| devices.open_detail_later(id, cx));
                    }
                }
            },
        )
        .detach();
        let scroll = self.content_scroll.clone();
        models.update(cx, |models, _| models.use_scroll(scroll));
        self.models = Some(models);
        cx.notify();
    }

    pub fn attach_devices(&mut self, devices: Entity<Devices>, cx: &mut Context<Self>) {
        cx.observe(&devices, |_, _, cx| cx.notify()).detach();
        self.devices = Some(devices.clone());
        // Test launches only: a background screenshot cannot click. `list` shows Devices, `1`
        // opens Add Device on SSH, and an SSH alias also presses its Set Up button.
        if let Ok(test) = std::env::var("HUSHPEN_TEST_ADD_DEVICE") {
            self.select(View::Devices, cx);
            devices.update(cx, |devices, cx| match test.as_str() {
                "list" => {}
                "1" | "" => devices.select_method(crate::devices::AddMethod::Remote, cx),
                host => {
                    devices.select_method(crate::devices::AddMethod::Remote, cx);
                    devices.request(crate::devices::Request::SetupSsh { host: host.into() }, cx);
                }
            });
        }
        cx.notify();
    }

    /// Shows the Sync section on Devices and repaints when a sync starts or ends.
    pub fn attach_sync(&mut self, sync: Entity<crate::sync::Sync>, cx: &mut Context<Self>) {
        cx.observe(&sync, |_, _, cx| cx.notify()).detach();
        self.sync = Some(sync);
        cx.notify();
    }

    /// Shows the microphone panel on Home and repaints when the microphone changes.
    pub fn attach_mic(&mut self, mic: Entity<Mic>, cx: &mut Context<Self>) {
        cx.observe(&mic, |_, _, cx| cx.notify()).detach();
        self.mic = Some(mic);
        cx.notify();
    }

    pub fn active(&self) -> View {
        self.active
    }

    pub fn select(&mut self, view: View, cx: &mut Context<Self>) {
        // Its row is away while the switch is off, and so is the page.
        let view = if view == View::Agents && !self.rows().contains(&view) {
            View::Home
        } else {
            view
        };
        if self.active != view {
            let left = std::mem::replace(&mut self.active, view);
            self.content_scroll.set_offset(Point::default());
            self.edge_pull = motion::EdgePull::default();
            if let Some(history) = &self.history {
                history.update(cx, |history, _| history.dismiss_report());
            }
            hook::record_event("view", view.key());
            // History may have lost a text that was read, or got one from another device.
            if view == View::TalkBack
                && let Some(read) = self
                    .files
                    .as_ref()
                    .and_then(|files| files.read(cx).read_aloud().cloned())
            {
                read.update(cx, |read, _| read.load_recents());
            }
            if let Some(storage) = &self.storage
                && let Err(error) = storage
                    .settings
                    .set_internal_later(LAST_VIEW, json!(view.key()))
            {
                log::warn!("could not save the last view: {error}");
            }
            // A tray action can leave Models while a details sheet is open.
            if let Some(models) = &self.models {
                models.update(cx, |models, cx| {
                    models.dismiss_details(cx);
                    models.dismiss_packs(cx);
                    models.dismiss_access(cx);
                });
            }
            if let Some(voices) = &self.voices {
                voices.update(cx, |voices, cx| voices.dismiss(cx));
            }
            if let Some(devices) = &self.devices {
                devices.update(cx, |devices, cx| {
                    devices.close(cx);
                    if view == View::Devices {
                        devices.opened(cx);
                    } else {
                        devices.hidden();
                    }
                });
            }
            if let Some(tuning) = self
                .settings
                .as_ref()
                .and_then(|s| s.read(cx).tuning.clone())
            {
                tuning.update(cx, |tuning, cx| tuning.dismiss(cx));
            }
            if let Some(settings) = &self.settings {
                settings.update(cx, |settings, cx| {
                    settings.dismiss_prompt(cx);
                    settings.drop_query(cx);
                    // The next visit starts on General again.
                    if !view.in_settings() {
                        settings.open_page(settings::SettingsPage::General, cx);
                    }
                    // These views draw it, so it was seen. A failure that came in on another
                    // view stays until one of them shows it.
                    if matches!(
                        left,
                        View::Home | View::Models | View::Devices | View::Settings
                    ) {
                        settings.notice = None;
                    }
                });
            }
            if left == View::Agents
                && let Some(agents) = &self.agents
            {
                agents.update(cx, |agents, cx| agents.leave(cx));
            }
            if let Some(dictionary) = &self.dictionary {
                dictionary.update(cx, |dictionary, cx| dictionary.dismiss_preview(cx));
            }
            if let Some(read) = self.read_aloud(cx) {
                // A voice model may have downloaded in Models since Read aloud last looked.
                if matches!(view, View::TalkBack | View::Settings) {
                    read.update(cx, |read, cx| read.refresh(cx));
                }
            }
            if view == View::Models
                && let Some(models) = &self.models
            {
                models.update(cx, |models, cx| models.opened(cx));
            }
            // The Settings view re-reads launch at login from the system.
            if view == View::Settings
                && let Some(settings) = &self.settings
            {
                settings.update(cx, |settings, cx| settings.opened(cx));
            }
            cx.notify();
        }
    }

    /// Opens Settings on `page`: the deep link of the hook and of any "open Settings at X".
    pub fn open_settings(&mut self, page: settings::SettingsPage, cx: &mut Context<Self>) {
        self.select(View::Settings, cx);
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| {
                settings.drop_query(cx);
                settings.open_page(page, cx);
            });
        }
        cx.notify();
    }

    /// Whether the view is a page of Settings with a way back to General. General has none.
    fn under_general(&self, cx: &App) -> bool {
        self.active.in_settings()
            && (self.active != View::Settings
                || self.settings_page(cx) != settings::SettingsPage::General)
    }

    /// Back in the title bar: every page of Settings goes back to General.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        if self.under_general(cx) {
            self.open_settings(settings::SettingsPage::General, cx);
        }
    }

    /// The page Settings shows, or General before Settings is attached.
    fn settings_page(&self, cx: &App) -> settings::SettingsPage {
        self.settings
            .as_ref()
            .map_or(settings::SettingsPage::General, |s| s.read(cx).page)
    }

    /// Opens a view as a press on its row of the sidebar does. Settings opens on General, from its
    /// own pages too.
    pub fn open(&mut self, view: View, cx: &mut Context<Self>) {
        if view == View::Settings {
            self.open_settings(settings::SettingsPage::General, cx);
        } else {
            self.select(view, cx);
        }
    }

    /// Focuses the sidebar row at `at`, counted in [`Shell::rows`].
    fn focus_nav(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.rows().get(at) {
            window.focus(&self.nav_focus[view.index()], cx);
        }
    }

    fn nav_key(
        &mut self,
        view: View,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.rows();
        let index = rows.iter().position(|v| *v == view).unwrap_or(0);
        let last = rows.len() - 1;
        match event.keystroke.key.as_str() {
            "enter" | "space" => self.open(view, cx),
            "down" => self.focus_nav((index + 1).min(last), window, cx),
            "up" => self.focus_nav(index.saturating_sub(1), window, cx),
            "home" => self.focus_nav(0, window, cx),
            "end" => self.focus_nav(last, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The app icon, the word "Hushpen" and one short line on its version, under the window
    /// controls.
    fn sidebar_app(&self, palette: Palette, scale: f32, cx: &App) -> impl IntoElement + use<> {
        let version = self
            .updater
            .as_ref()
            .map(|updater| updater.read(cx).short_status());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::SM + space::XXS))
            .px(px(space::SM + size::NAV_ITEM_PADDING))
            .pb(px(space::MD))
            .on_mouse_down(MouseButton::Left, start_move)
            .child(
                gpui_kit::img(crate::assets::app_icon(size::SIDEBAR_BADGE, scale))
                    .flex_none()
                    .size(px(size::SIDEBAR_BADGE)),
            )
            .child(
                div()
                    .min_w_0()
                    .child(
                        ui::title(palette)
                            .id(hook::id("sidebar", "name"))
                            .test_support()
                            .aria_label("Hushpen")
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Hushpen"),
                    )
                    .children(version.map(|text| {
                        ui::secondary(palette)
                            .id(hook::id("sidebar", "version"))
                            .test_support()
                            .aria_label(text.clone())
                            .child(text)
                    })),
            )
    }

    /// The strip at the top of the window, with the window controls on the chrome center line.
    /// It is also the place to drag the window by. On macOS AppKit draws the traffic lights over
    /// it (see `window_chrome::traffic_light_position`); on Linux the app draws the circles.
    fn title_bar(
        &self,
        id: gpui_kit::SharedString,
        // Only the drawn Linux controls need the context.
        #[cfg_attr(target_os = "macos", expect(unused_variables))] cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let strip = div()
            .id(id)
            .test_support()
            .h(px(space::SIDEBAR_TOP))
            .w_full()
            .flex_none()
            .flex()
            .items_start()
            .pl(px(size::TRAFFIC_LIGHT_INSET))
            .pr(px(space::SM))
            .on_mouse_down(MouseButton::Left, start_move);
        #[cfg(not(target_os = "macos"))]
        let strip = strip.child(
            div()
                .flex_none()
                .mt(px(theme::chrome_top(size::TRAFFIC_LIGHT)))
                .child(crate::window_controls::controls(cx)),
        );
        strip
    }

    fn nav_item(
        &self,
        view: View,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // The Transcribe tab is part of Home, an open meeting of History, and
        // Models, Devices and About of Settings.
        let active = view == self.active
            || (view == View::Settings && self.active.in_settings())
            || (view == View::Home && self.active == View::Manual)
            || (view == View::History && self.active == View::Notes);
        nav_row(
            hook::id("sidebar", view.key()),
            view.title(),
            view.icon(),
            active,
            palette,
            &self.nav_focus[view.index()],
            window,
            cx,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(view, cx)))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            this.nav_key(view, event, window, cx)
        }))
    }

    /// Whether Hushpen can dictate now, for a screen reader only: the pill and Record already show
    /// it. Nothing before dictation is attached.
    fn spoken_status(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let dictation = self.dictation.as_ref()?.read(cx);
        let status = match dictation.phase(cx) {
            Phase::Listening => "Listening",
            Phase::Transcribing => "Transcribing",
            _ if dictation.can_record(cx) && !dictation.no_microphone(cx) => "Ready to dictate",
            _ => "Not ready to dictate",
        };
        Some(
            div()
                .id(hook::id("sidebar", "status"))
                .test_support()
                .role(Role::Status)
                .aria_label(status)
                .absolute()
                .size(px(0.0)),
        )
    }

    fn sidebar(
        &self,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut items: Vec<AnyElement> = self
            .rows()
            .into_iter()
            .map(|view| self.nav_item(view, palette, window, cx).into_any_element())
            .collect();
        // Settings, the last one, stands alone at the bottom.
        let settings = items.pop();
        let look = chrome::sidebar(cx);
        let panel = div()
            .id(hook::id("sidebar", "panel"))
            .test_support()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(space::SIDEBAR_WIDTH))
            .h_full()
            .overflow_hidden()
            .rounded_l(px(look.window_radius()));
        // No fill where the sidebar is see-through: the native material on macOS, what is
        // behind the window on a composited Linux.
        let panel = match look.fill(palette.appearance.is_dark()) {
            Some(fill) => panel.bg(fill),
            None => panel,
        };
        let list = |items: Vec<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(space::XXS))
                .px(px(space::SM))
                .children(items)
        };
        panel
            .child(self.title_bar(hook::id("sidebar", "top"), cx))
            .child(self.sidebar_app(palette, window.scale_factor(), cx))
            .child(list(items))
            .child(div().flex_1())
            .child(list(settings.into_iter().collect()).pb(px(space::SM)))
            .children(self.spoken_status(cx))
    }
}

/// The width of the window from which the cards of Settings stand in two columns. At this width
/// every name still has one line of help.
pub const TWO_COLUMNS: f32 = 1160.0;

/// One row of the sidebar, filled while `active`. The fill fades from the row that was picked
/// before to this one, and a lighter one follows the pointer.
#[expect(clippy::too_many_arguments, reason = "the look of a row and its place")]
fn nav_row(
    id: gpui_kit::SharedString,
    title: &'static str,
    icon: IconName,
    active: bool,
    palette: Palette,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> impl StatefulInteractiveElement + Styled + IntoElement + use<> {
    let (over, follow) = motion::hover(&id, window, cx);
    let picked = if active { 1.0 } else { 0.0 };
    let picked = motion::toward(format!("{id}.picked"), picked, motion::SLIDE, window, cx);
    let fill = motion::blend(
        theme::faded(palette.hover(), over),
        palette.selection,
        picked,
    );
    let tone = if active {
        palette.label
    } else {
        palette.label_secondary
    };
    let row = div()
        .flex()
        .items_center()
        .gap(px(space::SM + space::XXS))
        .w_full()
        .h(px(size::NAV_ITEM_HEIGHT))
        .flex_none()
        .px(px(size::NAV_ITEM_PADDING))
        .rounded(px(radius::SELECTION))
        .text_token(BODY)
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone)
        .child(
            svg()
                .path(icon.path())
                .size(px(size::NAV_ICON))
                .flex_none()
                .text_color(tone),
        )
        .child(title)
        .id(id)
        .test_support()
        .track_focus(focus)
        .role(Role::Button)
        .aria_label(title)
        .cursor_pointer()
        .on_hover(follow)
        .active(move |style| style.bg(palette.selection))
        // Keyboard focus is a fill a step above the row's own (D-32).
        .focus_visible(move |style| {
            style.bg(if active {
                palette.focus()
            } else {
                palette.hover()
            })
        });
    if fill.a > 0.0 { row.bg(fill) } else { row }
}

impl Shell {
    /// The title sits in the title bar area, on the chrome center line with the window controls,
    /// and has no line under it. Every page of Settings but General has the way back to it before
    /// the title and the search field at the right end, on the same line. Home and Manual put the
    /// Home | Transcribe tabs there. A new title and new controls fade in where they
    /// are, with no travel.
    fn toolbar(
        &self,
        shell: &Entity<Shell>,
        palette: Palette,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let search = self.search_field(cx).map(|field| {
            let shell = shell.clone();
            div()
                .mt(px(theme::chrome_top(size::BUTTON_HEIGHT)))
                // A press in the field places the caret; it must not move the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    shell.update(cx, |shell, cx| shell.search_key(event, window, cx))
                })
                .child(field)
        });
        let page = (self.active == View::Settings).then(|| self.settings_page(cx));
        let back = self.under_general(cx).then(|| {
            let (shell, settings) = (shell.clone(), self.settings.as_ref());
            let focus = settings.map(|s| s.read(cx).control_focus[settings::slots::BACK].clone());
            div()
                .flex_none()
                .mt(px(theme::chrome_top(size::BUTTON_HEIGHT)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(ui::back_to(
                    palette,
                    hook::id("settings", "back"),
                    settings::SettingsPage::General.title(),
                    focus.as_ref(),
                    move |_, cx| shell.update(cx, |shell, cx| shell.back(cx)),
                ))
        });
        let reset = self
            .shortcuts
            .as_ref()
            .filter(|_| page == Some(settings::SettingsPage::Shortcuts))
            .map(|shortcuts| {
                div()
                    .flex_none()
                    .mt(px(theme::chrome_top(size::BUTTON_HEIGHT)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(crate::shortcuts::panel::reset_button(shortcuts, cx))
            });
        let on_home = matches!(self.active, View::Home | View::Manual);
        let mut buttons: Vec<AnyElement> = Vec::new();
        if on_home {
            let tabs = home::tabs(shell, self.files.as_ref(), self.active, &self.tab_focus, cx);
            buttons.extend(tabs.map(IntoElement::into_any_element));
        }
        match (self.active, &self.dictation, &self.history) {
            (View::Home, Some(dictation), _) => {
                buttons.push(dictation::panel::record(dictation, cx));
            }
            (View::History, _, Some(history)) => {
                buttons.extend(history::panel::toolbar(history, cx));
            }
            (View::TalkBack, _, _) => {
                if let Some(read) = self.read_aloud(cx) {
                    let keys = self.shortcuts.as_ref();
                    buttons.extend(read_aloud::page::toolbar(&read, keys, shell, window, cx));
                }
            }
            _ => {}
        }
        let buttons = (!buttons.is_empty()).then(|| {
            div()
                .mt(px(theme::chrome_top(size::BUTTON_HEIGHT)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex_none()
                .flex()
                .gap(px(space::MD))
                .children(buttons)
        });
        // The Transcribe tab keeps the Home title.
        // Settings names its page, also over what a search found.
        let (title, subtitle) = if on_home {
            (View::Home.title(), self.active.subtitle())
        } else if let Some(page) = page {
            (page.title(), page.subtitle())
        } else {
            (self.active.title(), self.active.subtitle())
        };
        let mut shown = |id, key| {
            let at = motion::change(hook::id("toolbar", id), key, motion::BASE, window, cx);
            motion::fade(at)
        };
        let title_shown = shown("title", title);
        let controls_shown = shown(
            "controls",
            match self.active {
                View::Home | View::Manual => "tabs",
                View::Settings if page == Some(settings::SettingsPage::General) => "general",
                View::Settings | View::Devices | View::About => "settings",
                View::Models => "models",
                View::History => "history",
                View::TalkBack => "talkback",
                _ => "",
            },
        );
        let line = || div().flex().items_center().h(px(2.0 * size::CHROME_CENTER));
        div()
            .id(hook::id("toolbar", "drag"))
            .test_support()
            .relative()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(space::LG))
            .flex_none()
            .w_full()
            .h(px(space::TOOLBAR_HEIGHT))
            .px(crate::window_chrome::page_margin(window))
            .on_mouse_down(MouseButton::Left, start_move)
            .children(back)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    // Words that do not fit beside the title go to a second line, which this
                    // clips: they show whole or not at all.
                    .flex_wrap()
                    .content_start()
                    .overflow_hidden()
                    .gap_x(px(space::MD))
                    .h(px(2.0 * size::CHROME_CENTER))
                    .child(
                        line().flex_none().child(
                            div()
                                .id(hook::id("view", "title"))
                                .test_support()
                                .aria_label(title)
                                .truncate_tight()
                                .text_token(TOOLBAR_TITLE)
                                .text_color(theme::faded(palette.label, title_shown))
                                .child(title),
                        ),
                    )
                    .child(
                        line().min_w_0().child(
                            div()
                                .id(hook::id("view", "subtitle"))
                                .test_support()
                                .aria_label(subtitle)
                                .truncate()
                                .text_token(BODY)
                                .text_color(theme::faded(palette.label_secondary, title_shown))
                                .child(subtitle),
                        ),
                    ),
            )
            .children(reset.map(|reset| reset.opacity(title_shown)))
            .children(search.map(|search| search.opacity(controls_shown)))
            .children(buttons.map(|buttons| buttons.opacity(controls_shown)))
    }

    /// The search field of the active view, for the right end of the title row: the pages of
    /// Settings, with Devices and About, Models, and History have one. General has its own, over
    /// the list of the other settings.
    fn search_field(&self, cx: &App) -> Option<AnyElement> {
        match self.active {
            View::History => self
                .history
                .as_ref()
                .map(|history| history::panel::search_field(history, cx).into_any_element()),
            View::Settings | View::Devices | View::About => self
                .settings
                .as_ref()
                .filter(|_| self.under_general(cx))
                .and_then(|settings| settings::search_field(settings, cx))
                .map(IntoElement::into_any_element),
            View::Models => self
                .models
                .as_ref()
                .and_then(|models| models::panel::search_field(models, cx))
                .map(IntoElement::into_any_element),
            _ => None,
        }
    }

    /// Esc in the search: the first clears the query, the next leaves the field.
    fn search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Enter in the Settings search opens the page of the first row it found.
        if event.keystroke.key.as_str() == "enter"
            && matches!(self.active, View::Settings | View::Devices | View::About)
            && let Some(settings) = self.settings.clone()
        {
            if settings.update(cx, |settings, cx| settings.open_first_hit(window, cx)) {
                window.focus(&self.shell_focus, cx);
                cx.stop_propagation();
            }
            return;
        }
        if event.keystroke.key.as_str() != "escape" {
            return;
        }
        let cleared = match self.active {
            View::Home | View::History => self
                .history
                .clone()
                .map(|history| history.update(cx, |history, cx| history.clear_search(window, cx))),
            View::Settings | View::Devices | View::About => self.settings.clone().map(|settings| {
                settings.update(cx, |settings, cx| settings.clear_search(window, cx))
            }),
            View::Models => self
                .models
                .clone()
                .map(|models| models.update(cx, |models, cx| models.clear_search(window, cx))),
            _ => None,
        };
        let Some(cleared) = cleared else {
            return;
        };
        if !cleared {
            window.focus(&self.shell_focus, cx);
        }
        cx.stop_propagation();
    }

    /// Cmd+F on macOS, Ctrl+F on Linux: on a view with a search, the caret goes to it.
    /// Cmd+[ (Ctrl+[ on Linux) on a page of Settings, and Esc with nothing focused, go back to
    /// General.
    fn find_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.under_general(cx)
            && ((keystroke.key.as_str() == "[" && keystroke.modifiers.secondary())
                || (keystroke.key.as_str() == "escape" && self.shell_focus.is_focused(window)))
        {
            self.back(cx);
            cx.stop_propagation();
            return;
        }
        if keystroke.key.as_str() != "f" || !keystroke.modifiers.secondary() {
            return;
        }
        let search = match self.active {
            View::Home => self.history.as_ref().map(|history| {
                // The field is at the end of the page.
                self.content_scroll.scroll_to_bottom();
                history.read(cx).search_input().clone()
            }),
            View::History => self
                .history
                .as_ref()
                .map(|history| history.read(cx).search_input().clone()),
            View::Settings | View::Devices | View::About => {
                let on_general = !self.under_general(cx);
                self.settings.as_ref().and_then(|settings| {
                    settings.update(cx, |settings, cx| {
                        // The field of General is under its cards.
                        settings.reveal_field = on_general;
                        cx.notify();
                        settings.search.clone()
                    })
                })
            }
            View::Models => self
                .models
                .as_ref()
                .and_then(|models| models.read(cx).search_field_state().cloned()),
            View::Notes => self
                .notes
                .as_ref()
                .map(|notes| notes.read(cx))
                .filter(|notes| notes.open().is_none())
                .map(|notes| notes.search_input().clone()),
            _ => None,
        };
        if let Some(search) = search {
            search.update(cx, |input, cx| input.focus(window, cx));
            cx.stop_propagation();
        }
    }

    /// The title bar and the active view. `arrival` is how far the view has come in since it was
    /// picked, from 0 to 1.
    fn content(
        &self,
        shell: &Entity<Shell>,
        palette: Palette,
        arrival: f32,
        pull: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        let view = self.active;
        let margin = crate::window_chrome::page_margin(window);
        let target = shell.downgrade();
        // What the search found takes the place of the page. Settings draws its own hits, and
        // Models searches its models.
        let found = self
            .settings
            .as_ref()
            .filter(|_| matches!(view, View::Devices | View::About))
            .filter(|settings| !settings.read(cx).query.trim().is_empty())
            .map(|settings| settings::hits(settings, cx));
        let body = match (
            &self.mic,
            &self.models,
            &self.dictionary,
            &self.history,
            view,
        ) {
            _ if found.is_some() => div().w_full().children(found).into_any_element(),
            (_, _, _, _, View::Home) => {
                match &self.home {
                    Some(home) => {
                        let (settings, dictation) = (self.settings.clone(), self.dictation.clone());
                        // What needs an answer is above the numbers. Without any there is no group.
                        let mut attention = dictation.as_ref().map_or_else(Vec::new, |dictation| {
                            dictation::panel::home_rows(dictation, shell, cx)
                        });
                        if let Some(settings) = &settings {
                            attention.extend(settings::attention(settings, dictation.as_ref(), cx));
                        }
                        home.update(cx, |home, _| home.quick = settings.zip(Some(dictation)));
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(size::CARD_GAP))
                            .w_full()
                            .children((!attention.is_empty()).then(|| {
                                ui::group(hook::id("home", "attention"), palette, attention)
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .on_key_down({
                                        let shell = shell.clone();
                                        move |event: &KeyDownEvent, window, cx| {
                                            shell.update(cx, |shell, cx| {
                                                shell.search_key(event, window, cx)
                                            })
                                        }
                                    })
                                    .child(home.clone()),
                            )
                            .into_any_element()
                    }
                    None => placeholder(view, palette).into_any_element(),
                }
            }
            (_, Some(models), _, _, View::Models) => {
                models::panel::render(models, self.settings.as_ref(), cx).into_any_element()
            }
            (_, _, _, Some(history), View::History) => history::panel::render(history, window, cx),
            (_, _, Some(dictionary), _, View::Dictionary) => {
                dictionary::panel::render(dictionary, cx).into_any_element()
            }
            (_, _, _, _, View::Notes) => match &self.notes {
                Some(notes) => notes::panel::render(notes, cx).into_any_element(),
                None => placeholder(view, palette).into_any_element(),
            },
            (_, _, _, _, View::Manual) => match &self.files {
                Some(files) => files::panel::render(files, cx).into_any_element(),
                None => placeholder(view, palette).into_any_element(),
            },
            (_, _, _, _, View::Agents) => match &self.agents {
                Some(agents) => {
                    let read = self.read_aloud(cx);
                    agents_page::panel::render(agents, read.as_ref(), shell, window, cx)
                }
                None => placeholder(view, palette).into_any_element(),
            },
            (_, _, _, _, View::TalkBack) => match self.read_aloud(cx) {
                Some(read) => {
                    let (settings, keys) = (self.settings.as_ref(), self.shortcuts.as_ref());
                    read_aloud::page::render(&read, settings, keys, window, cx)
                }
                None => placeholder(view, palette).into_any_element(),
            },
            (_, _, _, _, View::Devices) => match &self.devices {
                Some(devices) => div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XXXL))
                    .w_full()
                    .child(crate::devices::panel::render(devices, cx))
                    .children(self.settings.as_ref().and_then(|settings| {
                        if devices.read(cx).settings.routes_online_cleanup() {
                            return None;
                        }
                        settings::model_controls(settings, View::Devices, false, cx)
                    }))
                    .children(
                        self.sync
                            .as_ref()
                            .map(|sync| crate::sync::panel::render(sync, cx)),
                    )
                    .into_any_element(),
                None => placeholder(view, palette).into_any_element(),
            },
            (_, _, _, _, View::Settings) => match &self.settings {
                Some(settings) => {
                    let around = settings::Around {
                        shell,
                        shortcuts: self.shortcuts.as_ref(),
                        dictation: self.dictation.as_ref(),
                        wide: window.viewport_size().width >= px(TWO_COLUMNS),
                    };
                    settings::render(settings, &around, window, cx)
                }
                None => placeholder(view, palette).into_any_element(),
            },
            (_, _, _, _, View::About) => match &self.about {
                Some(about) => about::render(about, window.scale_factor(), cx).into_any_element(),
                None => placeholder(view, palette).into_any_element(),
            },
            _ => placeholder(view, palette).into_any_element(),
        };
        div()
            .id(hook::id("content", "pane"))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_r(px(chrome::sidebar(cx).window_radius()))
            .bg(palette.content)
            .child(self.toolbar(shell, palette, window, cx))
            .children(
                self.updater
                    .as_ref()
                    .and_then(|updater| updater::banner(updater, margin, cx))
                    .map(|banner| motion::joining("update.joining", banner)),
            )
            .children(
                self.devices
                    .as_ref()
                    .and_then(|devices| crate::devices::panel::removed_banner(devices, margin, cx))
                    .map(|banner| motion::joining("devices.joining", banner)),
            )
            .child(
                if matches!(view, View::History if self.history.is_some())
                    || matches!(view, View::TalkBack if self.read_aloud(cx).is_some())
                {
                    // The two sides of these pages scroll on their own, so the page takes the height.
                    div()
                        .id(hook::id("content", "fixed"))
                        .flex_1()
                        .min_h_0()
                        .child(motion::arrive(
                            div()
                                .size_full()
                                .px(margin)
                                .pt(px(space::SM))
                                .pb(px(space::XXL))
                                .child(body),
                            arrival,
                            motion::TRAVEL,
                        ))
                        .into_any_element()
                } else {
                    div()
                        .id(hook::id("content", "scroll"))
                        .test_support()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.content_scroll)
                        .on_scroll_wheel(move |event, _, cx| {
                            let gpui_kit::ScrollDelta::Pixels(delta) = event.delta else {
                                return;
                            };
                            if !motion::animates(cx) || delta.y.abs() <= delta.x.abs() {
                                return;
                            }
                            let _ = target.update(cx, |shell, cx| {
                                let scroll = &shell.content_scroll;
                                if shell.edge_pull.pull(
                                    delta.y.into(),
                                    scroll.offset().y.into(),
                                    scroll.max_offset().y.into(),
                                    cx.background_executor().now(),
                                ) {
                                    cx.notify();
                                }
                            });
                        })
                        .child(motion::arrive(
                            div()
                                .top(px(pull))
                                .w_full()
                                .px(margin)
                                .pt(px(space::SM))
                                .pb(px(space::XXXL))
                                .child(body),
                            arrival,
                            motion::TRAVEL,
                        ))
                        .child(ui::edge_fade(&self.content_scroll, palette.content))
                        .into_any_element()
                },
            )
    }
}

fn placeholder(view: View, palette: Palette) -> impl IntoElement {
    div()
        .id(hook::id(view.key(), "placeholder"))
        .test_support()
        .text_color(palette.label_secondary)
        .child("This screen could not load. Quit Hushpen and open it again.")
}

fn start_move(event: &MouseDownEvent, window: &mut Window, _cx: &mut gpui_kit::App) {
    // A double click must not reach the window manager as a second move.
    if event.click_count == 1 {
        window.start_window_move();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity();
        theme::sync(window);
        let palette = theme::palette(cx);
        self.rendered = palette.appearance;
        let frame = div()
            .id("shell")
            .role(Role::Group)
            .aria_label("Hushpen")
            .track_focus(&self.shell_focus)
            .capture_key_down(|event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if cfg!(target_os = "macos")
                    && key.key == "w"
                    && key.modifiers.platform
                    && !key.modifiers.shift
                    && !key.modifiers.alt
                    && !key.modifiers.control
                    && !key.modifiers.function
                {
                    cx.stop_propagation();
                    crate::main_window::step_aside(cx);
                }
            })
            .on_key_down(cx.listener(Self::find_key))
            // Cmd+W that lands in this window closes it. AppKit's main window (what the global
            // handler checks) can be another window or none while this one has the keys.
            .on_action(|_: &crate::actions::CloseWindow, _, cx| crate::main_window::step_aside(cx))
            .flex()
            .size_full()
            .overflow_hidden()
            .text_color(palette.label)
            .font_family(theme::FONT_FAMILY)
            .text_token(BODY);
        // With a compositor the Linux window is see-through: rounded corners and a hairline
        // edge, like the frame macOS draws. Without one it stays square and opaque.
        let look = chrome::sidebar(cx);
        let frame = if look == chrome::Sidebar::Blurred {
            frame
                .rounded(px(look.window_radius()))
                .border(theme::hairline())
                .border_color(palette.separator)
        } else {
            frame
        };
        let onboarding = self.onboarding.clone().filter(|o| o.read(cx).active());
        if self.onboarding_shown && onboarding.is_none() {
            // The control that held focus left with onboarding, and with no focus the keys reach
            // no handler.
            let home = self.shell_focus.clone();
            window.defer(cx, move |window, cx| window.focus(&home, cx));
        }
        if onboarding.is_some() && window.focused(cx).is_none() {
            // A control can leave the page while it has focus, such as the Download button when
            // the model is ready. Onboarding repaints every second, so the loss is seen here.
            let home = self.shell_focus.clone();
            window.defer(cx, move |window, cx| window.focus(&home, cx));
        }
        self.onboarding_shown = onboarding.is_some();
        match onboarding {
            // Opaque: the window is transparent on macOS and onboarding has no sidebar.
            Some(onboarding) => {
                // The info button of a model row opens its details sheet on the model step.
                let sheet = (onboarding.read(cx).step() == hushpen_core::onboarding::Step::Model)
                    .then(|| onboarding.read(cx).models().clone())
                    .and_then(|models| models::sheet::render(&models, window, cx));
                let onboarding_scroll =
                    ui::scroll_handle(hook::id("onboarding", "place"), window, cx);
                let page = ui::covered(sheet.is_some(), || {
                    onboarding::panel::render(&onboarding, window, cx).into_any_element()
                });
                // The step keeps its size, so in the larger window it sits a little lower. Every
                // step starts on the same line, whatever its height.
                let spare = window.viewport_size().height
                    - px(crate::window_chrome::frame(window))
                    - crate::window_chrome::LEAST.height;
                let lead = (spare / 4.0).max(px(0.0));
                frame
                    .bg(palette.content)
                    .flex_col()
                    .child(self.title_bar(hook::id("onboarding", "title-bar"), cx))
                    .child(
                        div()
                            .id(hook::id("onboarding", "scroll"))
                            .test_support()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&onboarding_scroll)
                            .child(div().pt(lead).child(page))
                            .child(ui::edge_fade(&onboarding_scroll, palette.content)),
                    )
                    .relative()
                    .children(ui::sheet_leaving(sheet.is_some(), window, cx))
                    .children(sheet)
            }
            None => {
                // The data folder move covers every view, so it comes first.
                let sheet =
                    self.settings
                        .as_ref()
                        .and_then(|settings| crate::settings::move_sheet(settings, window, cx))
                        // A model with terms can be asked for in any view.
                        .or_else(|| models::access::render(self.models.as_ref()?, window, cx))
                        .or_else(|| {
                            let voices = self.voices.as_ref().filter(|_| {
                                matches!(self.active, View::TalkBack | View::Settings)
                            })?;
                            crate::voices::sheet::render(voices, window, cx)
                        })
                        .or_else(|| {
                            self.models
                                .as_ref()
                                .filter(|_| self.active == View::Models)
                                .and_then(|models| {
                                    // The details of a pack open over the packs and go back to them.
                                    models::sheet::render(models, window, cx)
                                        .or_else(|| models::packs::render(models, window, cx))
                                })
                        })
                        .or_else(|| {
                            let tuning = self
                                .settings
                                .as_ref()
                                .filter(|_| self.active == View::Settings)
                                .and_then(|settings| settings.read(cx).tuning.clone())?;
                            crate::enhance::sheet::render(&tuning, window, cx)
                        })
                        .or_else(|| {
                            let settings = self
                                .settings
                                .as_ref()
                                .filter(|_| self.active == View::Settings)?;
                            crate::settings::prompt_sheet(settings, window, cx)
                        })
                        .or_else(|| {
                            let dictionary = self
                                .dictionary
                                .as_ref()
                                .filter(|_| self.active == View::Dictionary)?;
                            dictionary::panel::preview_sheet(dictionary, window, cx)
                        })
                        .or_else(|| {
                            let agents = self
                                .agents
                                .as_ref()
                                .filter(|_| self.active == View::Agents)?;
                            agents_page::panel::sheet(agents, window, cx)
                        })
                        .or_else(|| {
                            let history = self
                                .history
                                .as_ref()
                                .filter(|_| self.active == View::History)?;
                            history::report::sheet(history, window, cx)
                        })
                        .or_else(|| {
                            let devices = self
                                .devices
                                .as_ref()
                                .filter(|_| self.active == View::Devices)?;
                            crate::devices::sheet::render(devices, window, cx)
                        });
                // The content of a newly picked view fades in and rises into place; the sidebar
                // and the title bar stay still.
                // Settings pages and open notes arrive the same way.
                let page = (self.active == View::Settings).then(|| self.settings_page(cx));
                let note_open = self.active == View::Notes
                    && self
                        .notes
                        .as_ref()
                        .is_some_and(|notes| notes.read(cx).open().is_some());
                let arrival = motion::change(
                    hook::id("content", "view"),
                    (self.active, page, note_open),
                    motion::BASE,
                    window,
                    cx,
                );
                if let Some(settings) = self.settings.clone() {
                    settings.update(cx, |settings, cx| settings.before_frame(window, cx));
                }
                let pull = self.edge_pull.frame(window, cx);
                let drop_area = self.drop_area(window, cx);
                let (sidebar, content) = ui::covered(sheet.is_some(), || {
                    let sidebar = self.sidebar(palette, window, cx).into_any_element();
                    (
                        sidebar,
                        self.content(&shell, palette, arrival, pull, window, cx)
                            .into_any_element(),
                    )
                });
                frame
                    .relative()
                    .on_drag_move::<ExternalPaths>(cx.listener(
                        |shell, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                            let paths = event.drag(cx).paths().to_vec();
                            shell.drag_moved(&paths, cx);
                        },
                    ))
                    .on_drop::<ExternalPaths>(
                        cx.listener(|shell, paths, _, cx| shell.dropped(paths, cx)),
                    )
                    .child(sidebar)
                    .child(content)
                    .children(ui::sheet_leaving(sheet.is_some(), window, cx))
                    .children(sheet)
                    .children(drop_area)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowOptions, size,
    };

    fn open(cx: &mut TestAppContext) -> (gpui_kit::AnyWindowHandle, Entity<Shell>) {
        cx.update(gpui_kit::init);
        cx.update(theme::install);
        open_window(cx)
    }

    fn open_window(cx: &mut TestAppContext) -> (gpui_kit::AnyWindowHandle, Entity<Shell>) {
        let (handle, shell) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Point::default(),
                        size: size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
                    })),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    theme::observe(window).detach();
                    cx.new(|cx| Shell::new(window, cx))
                },
            )
            .expect("open test window")
        });
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        (handle, shell)
    }

    fn render(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) {
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }

    fn rendered(cx: &mut TestAppContext, shell: &Entity<Shell>) -> theme::Appearance {
        shell.read_with(cx, |shell, _| shell.rendered_appearance())
    }

    fn rect(
        cx: &mut TestAppContext,
        handle: gpui_kit::AnyWindowHandle,
        id: &'static str,
    ) -> (f32, f32, f32, f32) {
        let bounds = cx
            .update_window(handle, |_, window, _| window.find(id).bounds())
            .unwrap();
        (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )
    }

    fn click(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle, id: &'static str) {
        cx.update_window(handle, |_, window, cx| window.click(id, cx))
            .unwrap();
        cx.run_until_parked();
    }

    fn press(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle, key: &'static str) {
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        cx.run_until_parked();
    }

    fn present(
        cx: &mut TestAppContext,
        handle: gpui_kit::AnyWindowHandle,
        id: &'static str,
    ) -> bool {
        cx.update_window(handle, |_, window, _| window.try_find(id).is_some())
            .unwrap()
    }

    fn focused(
        cx: &mut TestAppContext,
        handle: gpui_kit::AnyWindowHandle,
        id: &'static str,
    ) -> bool {
        cx.update_window(handle, |_, window, _| {
            window.find(id).focused() == Some(true)
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn the_shell_owns_the_flow_bar_for_its_whole_run(cx: &mut TestAppContext) {
        // The bar's window and the tray actions hold the bar weakly, and start-up drops its
        // own handle. Only the test hook kept the bar alive, so a build without the hook never
        // opened the flow bar.
        let (_window, shell) = open(cx);
        let rig = crate::controller::testkit::rig(cx, &[], "");
        let weak = cx.update(|cx| {
            let bar = cx.new(|_| {
                crate::flow_bar::FlowBar::new(
                    std::rc::Rc::clone(&rig.storage),
                    rig.controller.clone(),
                    rig.mic.clone(),
                )
            });
            shell.update(cx, |shell, _| shell.attach_flow_bar(bar.clone()));
            bar.downgrade()
        });
        cx.run_until_parked();
        assert!(
            weak.upgrade().is_some(),
            "the flow bar must outlive start-up without the test hook"
        );
    }

    /// A picked view fades in and rises into place once; the sidebar and the title bar stay
    /// still.
    #[gpui_kit::test]
    fn a_picked_view_rises_into_place_while_the_chrome_stays_still(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        cx.update(|cx| cx.set_global(motion::tests::Play));
        let home = rect(cx, handle, "home.placeholder");
        let row = rect(cx, handle, "sidebar.history");
        let title = rect(cx, handle, "view.title");
        click(cx, handle, "sidebar.history");
        render(cx, handle);
        let rising = rect(cx, handle, "history.placeholder");
        assert_eq!(rising.1 - home.1, motion::TRAVEL, "it starts lower");
        assert_eq!(
            rect(cx, handle, "sidebar.history"),
            row,
            "the sidebar stays"
        );
        let moved = rect(cx, handle, "view.title");
        assert_eq!((moved.0, moved.1), (title.0, title.1), "the title stays");

        cx.executor().advance_clock(motion::BASE);
        cx.update_window(handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        render(cx, handle);
        assert_eq!(
            rect(cx, handle, "history.placeholder").1,
            home.1,
            "in place"
        );
        cx.executor().advance_clock(motion::BASE);
        render(cx, handle);
        assert_eq!(
            rect(cx, handle, "history.placeholder").1,
            home.1,
            "a later frame does not play it again"
        );
    }

    #[gpui_kit::test]
    fn home_is_active_at_first_launch(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        assert_eq!(shell.read_with(cx, |shell, _| shell.active()), View::Home);
        assert!(present(cx, handle, "view.title"));
        assert!(present(cx, handle, "home.placeholder"));
    }

    fn storage_at(root: &std::path::Path) -> Rc<Storage> {
        let data = hushpen_store::data_dir::DataDir::open(root).unwrap();
        Rc::new(crate::storage::open(data).unwrap())
    }

    fn attach_storage(cx: &mut TestAppContext, shell: &Entity<Shell>, storage: Rc<Storage>) {
        shell.update(cx, |shell, cx| shell.attach_storage(storage, cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_next_start_opens_the_view_that_was_open_at_quit(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("data");
        let (handle, shell) = open(cx);
        let storage = storage_at(&root);
        attach_storage(cx, &shell, Rc::clone(&storage));
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.active()),
            View::Home,
            "a first start opens Home"
        );
        shell.update(cx, |shell, cx| shell.select(View::Manual, cx));
        assert_eq!(storage.settings.get(LAST_VIEW), Some(json!("files")));
        click(cx, handle, "sidebar.history");
        assert_eq!(storage.settings.get(LAST_VIEW), Some(json!("history")));
        // As at quit.
        storage.settings.flush().unwrap();

        let (next_handle, next) = open_window(cx);
        attach_storage(cx, &next, storage_at(&root));
        assert_eq!(next.read_with(cx, |shell, _| shell.active()), View::History);
        render(cx, next_handle);
        assert!(present(cx, next_handle, "history.placeholder"));
    }

    /// Settings always opens on General, so a view that opens from it does not come back by
    /// itself.
    #[gpui_kit::test]
    fn a_last_view_inside_settings_opens_settings(cx: &mut TestAppContext) {
        for view in [View::Models, View::Devices, View::About, View::Settings] {
            let folder = tempfile::tempdir().unwrap();
            let storage = storage_at(&folder.path().join("data"));
            storage
                .settings
                .set_internal(LAST_VIEW, json!(view.key()))
                .unwrap();
            let (_, shell) = open(cx);
            attach_storage(cx, &shell, storage);
            let active = shell.read_with(cx, |shell, _| shell.active());
            assert_eq!(active, View::Settings, "{view:?}");
        }
    }

    #[gpui_kit::test]
    fn a_last_view_saved_on_notes_opens_home(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let storage = storage_at(&folder.path().join("data"));
        storage
            .settings
            .set_internal(LAST_VIEW, json!("notes"))
            .unwrap();
        let (_, shell) = open(cx);
        attach_storage(cx, &shell, storage);
        assert_eq!(shell.read_with(cx, |shell, _| shell.active()), View::Home);
    }

    #[gpui_kit::test]
    fn every_view_can_be_saved_as_the_last_view(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let (_, shell) = open(cx);
        let storage = storage_at(&folder.path().join("data"));
        attach_storage(cx, &shell, Rc::clone(&storage));
        storage
            .settings
            .set(agents_page::ENABLED, json!(true))
            .unwrap();
        for view in View::ALL.into_iter().rev() {
            shell.update(cx, |shell, cx| shell.select(view, cx));
            assert_eq!(
                storage.settings.get(LAST_VIEW),
                Some(json!(view.key())),
                "{view:?}"
            );
        }
    }

    #[gpui_kit::test]
    fn clicking_each_sidebar_item_opens_its_view(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        assert!(
            !present(cx, handle, "sidebar.files"),
            "Transcribe is a Home tab"
        );
        assert!(!present(cx, handle, "sidebar.notes"), "Notes has no row");
        for id in ["sidebar.models", "sidebar.devices", "sidebar.about"] {
            assert!(!present(cx, handle, id), "{id} opens from Settings");
        }
        assert!(!present(cx, handle, "sidebar.agents"), "off at first");
        let rows = View::SIDEBAR.into_iter();
        for (view, id) in rows.filter(|view| *view != View::Agents).zip([
            "sidebar.home",
            "sidebar.history",
            "sidebar.talkback",
            "sidebar.dictionary",
            "sidebar.settings",
        ]) {
            click(cx, handle, id);
            assert_eq!(shell.read_with(cx, |shell, _| shell.active()), view, "{id}");
            for other in View::ALL {
                let placeholder = format!("{}.placeholder", other.key());
                let placeholder: &'static str = Box::leak(placeholder.into_boxed_str());
                assert_eq!(
                    present(cx, handle, placeholder),
                    other == view,
                    "{placeholder} after {id}"
                );
            }
        }
    }

    /// Models, Devices and About open from Settings, so the title bar leads back to it, and the
    /// sidebar stays as it is.
    #[gpui_kit::test]
    fn the_views_inside_settings_go_back_to_it(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        let active = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.active());
        let row = rect(cx, handle, "sidebar.settings");
        click(cx, handle, "sidebar.settings");
        assert!(
            !present(cx, handle, "settings.back"),
            "General is the first"
        );
        let back = if cfg!(target_os = "macos") {
            "cmd-["
        } else {
            "ctrl-["
        };
        for view in [View::Models, View::Devices, View::About] {
            shell.update(cx, |shell, cx| shell.select(view, cx));
            render(cx, handle);
            assert_eq!(rect(cx, handle, "sidebar.settings"), row, "nothing moves");
            click(cx, handle, "settings.back");
            assert_eq!(active(cx), View::Settings, "the button on {view:?}");
            shell.update(cx, |shell, cx| shell.select(view, cx));
            press(cx, handle, back);
            assert_eq!(active(cx), View::Settings, "{back} on {view:?}");
        }
    }

    #[gpui_kit::test]
    fn the_keyboard_alone_moves_through_the_sidebar_and_opens_views(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        let active = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.active());

        press(cx, handle, "tab");
        assert!(
            focused(cx, handle, "sidebar.home"),
            "the first Tab lands in the sidebar"
        );
        press(cx, handle, "down");
        assert!(focused(cx, handle, "sidebar.history"));
        assert_eq!(active(cx), View::Home, "moving focus does not open a view");
        press(cx, handle, "enter");
        assert_eq!(active(cx), View::History);
        press(cx, handle, "tab");
        assert!(focused(cx, handle, "sidebar.talkback"));
        press(cx, handle, "tab");
        assert!(
            focused(cx, handle, "sidebar.dictionary"),
            "Tab also moves between items"
        );
        press(cx, handle, "space");
        assert_eq!(active(cx), View::Dictionary);
        press(cx, handle, "end");
        assert!(focused(cx, handle, "sidebar.settings"));
        press(cx, handle, "down");
        assert!(
            focused(cx, handle, "sidebar.settings"),
            "Down stops at the last item"
        );
        press(cx, handle, "enter");
        assert_eq!(active(cx), View::Settings);
        assert!(focused(cx, handle, "sidebar.settings"));
        press(cx, handle, "home");
        assert!(focused(cx, handle, "sidebar.home"));
        press(cx, handle, "up");
        assert!(
            focused(cx, handle, "sidebar.home"),
            "Up stops at the first item"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui_kit::test]
    fn only_close_and_minimize_traffic_lights_exist(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let mut rects = Vec::new();
        for id in ["window.close", "window.minimize"] {
            assert!(present(cx, handle, id), "{id}");
            let bounds = cx
                .update_window(handle, |_, window, _| window.find(id).bounds())
                .unwrap();
            rects.push((
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            ));
        }
        for id in ["window.maximize", "window.zoom", "window.fullscreen"] {
            assert!(!present(cx, handle, id), "{id}");
        }
        // The circles sit where the native ones do on macOS: 20 px in from the top left corner.
        assert_eq!(
            rects[0],
            (20.0, 20.0, 12.0, 12.0),
            "close: 12 px circle at (20, 20)"
        );
        assert_eq!(
            rects[1],
            (40.0, 20.0, 12.0, 12.0),
            "minimize: 8 px after close"
        );
    }

    #[cfg(target_os = "macos")]
    #[gpui_kit::test]
    fn macos_draws_no_window_controls(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        for id in [
            "window.close",
            "window.minimize",
            "window.maximize",
            "window.zoom",
            "window.fullscreen",
        ] {
            assert!(!present(cx, handle, id), "{id}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui_kit::test]
    fn the_close_light_hides_the_window_to_the_tray(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let calls = cx.update(|cx| crate::main_window::testkit::install_fake(cx, handle, true));
        click(cx, handle, "window.close");
        assert_eq!((calls.hidden.get(), calls.minimized.get()), (1, 0));
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui_kit::test]
    fn the_close_light_minimizes_when_no_tray_can_bring_the_window_back(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let calls = cx.update(|cx| crate::main_window::testkit::install_fake(cx, handle, false));
        click(cx, handle, "window.close");
        assert_eq!((calls.hidden.get(), calls.minimized.get()), (0, 1));
    }

    #[gpui_kit::test]
    fn the_layout_follows_the_design_tokens(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let sidebar = rect(cx, handle, "sidebar.panel");
        let toolbar = rect(cx, handle, "toolbar.drag");
        assert_eq!(sidebar.2, space::SIDEBAR_WIDTH);
        assert_eq!(sidebar.3, space::WINDOW_HEIGHT);
        assert_eq!(toolbar.3, space::TOOLBAR_HEIGHT);
        assert_eq!(toolbar.0, space::SIDEBAR_WIDTH);
        assert_eq!(toolbar.1, 0.0);
        assert_eq!(
            toolbar.2,
            space::WINDOW_WIDTH - space::SIDEBAR_WIDTH,
            "the toolbar spans the content pane"
        );
    }

    #[gpui_kit::test]
    fn the_content_pane_has_one_margin_and_groups_fill_its_width(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let scroll = rect(cx, handle, "content.scroll");
        assert_eq!(scroll.0, space::SIDEBAR_WIDTH);
        assert_eq!(scroll.2, space::WINDOW_WIDTH - space::SIDEBAR_WIDTH);
        let title = rect(cx, handle, "view.title");
        assert_eq!(
            title.0,
            space::SIDEBAR_WIDTH + space::PAGE_MARGIN,
            "title at the margin"
        );
        assert!(
            title.1 + title.3 <= space::TOOLBAR_HEIGHT,
            "the title sits in the title bar area"
        );
    }

    #[gpui_kit::test]
    fn sidebar_rows_share_one_height_2_px_apart_and_start_below_the_window_buttons(
        cx: &mut TestAppContext,
    ) {
        let (handle, _) = open(cx);
        let mut last_bottom = None;
        for view in View::SIDEBAR
            .into_iter()
            .filter(|view| *view != View::Agents)
        {
            let id: &'static str = Box::leak(format!("sidebar.{}", view.key()).into_boxed_str());
            let (x, y, width, height) = rect(cx, handle, id);
            assert_eq!(height, size::NAV_ITEM_HEIGHT, "{id}");
            assert_eq!(x, space::SM, "{id} has 8 px at its left");
            assert_eq!(width, space::SIDEBAR_WIDTH - 2.0 * space::SM, "{id}");
            match last_bottom {
                None => assert!(
                    y >= space::SIDEBAR_TOP,
                    "the first row is below the window buttons, at {y}"
                ),
                Some(_) if view == View::Settings => assert_eq!(
                    y + height,
                    space::WINDOW_HEIGHT - space::SM,
                    "Settings is at the bottom, as far from it as from the left"
                ),
                Some(bottom) => assert_eq!(y, bottom + space::XXS, "{id} follows its neighbor"),
            }
            last_bottom = Some(y + height);
        }
    }

    #[gpui_kit::test]
    fn the_sidebar_names_the_app_under_the_window_buttons(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let band = rect(cx, handle, "sidebar.top");
        assert_eq!(band.3, space::SIDEBAR_TOP, "the band stays 48 px");
        let label = cx
            .update_window(handle, |_, window, _| {
                window.find("sidebar.name").label().map(str::to_owned)
            })
            .unwrap();
        assert_eq!(label.as_deref(), Some("Hushpen"));
        let (x, y, w, h) = rect(cx, handle, "sidebar.name");
        assert!(y >= space::SIDEBAR_TOP, "below the window buttons, at {y}");
        let icon = space::SM + size::NAV_ITEM_PADDING;
        assert_eq!(
            x,
            icon + size::SIDEBAR_BADGE + space::SM + space::XXS,
            "beside the app icon, which starts on the line of the row icons"
        );
        assert!(x + w <= space::SIDEBAR_WIDTH - space::SM, "inside the band");
        assert!(
            y + h <= rect(cx, handle, "sidebar.home").1,
            "above the first row"
        );
    }

    /// The window controls and the view title share one center line. On macOS the native lights
    /// are not in the tree; `window_chrome` pins their math.
    #[gpui_kit::test]
    fn the_chrome_shares_one_center_line(cx: &mut TestAppContext) {
        let (handle, _) = open(cx);
        let mut ids = vec!["view.title", "view.subtitle"];
        if hushpen_core::os::Os::current() != hushpen_core::os::Os::Mac {
            ids.extend(["window.close", "window.minimize"]);
        }
        for id in ids {
            let (_, y, _, height) = rect(cx, handle, id);
            let center = y + height / 2.0;
            assert!(
                (center - size::CHROME_CENTER).abs() <= 0.5,
                "{id} centers at {center}, the chrome line is {}",
                size::CHROME_CENTER
            );
        }
    }

    #[gpui_kit::test]
    fn the_window_follows_the_system_appearance_live_and_keeps_its_state(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        click(cx, handle, "sidebar.history");
        shell.update(cx, |shell, _| {
            shell
                .content_scroll
                .set_offset(Point::new(px(0.0), px(-10.0)));
        });
        render(cx, handle);
        assert_eq!(
            rendered(cx, &shell),
            theme::Appearance::Light,
            "a light system"
        );
        let scroll = shell.read_with(cx, |shell, _| shell.content_scroll.offset());

        cx.update(|cx| theme::set_system(theme::System::Dark, cx));
        render(cx, handle);
        assert_eq!(
            rendered(cx, &shell),
            theme::Appearance::Dark,
            "a dark system"
        );
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.active()),
            View::History
        );
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.content_scroll.offset()),
            scroll,
            "the scroll position stays"
        );

        cx.update(|cx| theme::set_system(theme::System::Light, cx));
        render(cx, handle);
        assert_eq!(rendered(cx, &shell), theme::Appearance::Light);
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.active()),
            View::History
        );
    }

    #[gpui_kit::test]
    fn an_unknown_system_appearance_draws_dark(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        assert_eq!(rendered(cx, &shell), theme::Appearance::Light);
        cx.update(|cx| theme::set_system(theme::System::Unknown, cx));
        render(cx, handle);
        assert_eq!(rendered(cx, &shell), theme::Appearance::Dark);
    }

    #[gpui_kit::test]
    fn a_forced_palette_wins_over_the_system_until_it_is_released(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        cx.update(|cx| theme::force(Some(theme::Appearance::Dark), cx));
        render(cx, handle);
        assert_eq!(rendered(cx, &shell), theme::Appearance::Dark);
        cx.update(|cx| theme::set_system(theme::System::Light, cx));
        render(cx, handle);
        assert_eq!(
            rendered(cx, &shell),
            theme::Appearance::Dark,
            "a system change does not move a forced palette"
        );
        cx.update(|cx| theme::force(None, cx));
        render(cx, handle);
        assert_eq!(
            rendered(cx, &shell),
            theme::Appearance::Light,
            "back to the system"
        );
    }
}
