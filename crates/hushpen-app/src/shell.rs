//! The app window: sidebar, toolbar, window controls (drawn on Linux only), and the active view.

use crate::about::{self, About};
use crate::controller::Phase;
use crate::devices::Devices;
use crate::dictation::{self, Dictation};
use crate::dictionary::{self, Dictionary};
use crate::files::{self, DROP_GROUP, Files};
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
use crate::read_aloud::{ReadAloud, ReadRequest};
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
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, ExternalPaths, FocusHandle,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Point, Render, Role, ScrollHandle, StatefulInteractiveElement, Styled, Window,
    div, px, svg,
};
use hushpen_core::shortcut::Slot;
use serde_json::json;
use std::rc::Rc;

/// The view the window showed last, so the next start opens on it.
pub const LAST_VIEW: &str = "ui.lastView";

pub struct Shell {
    active: View,
    /// Holds focus at start. Key bindings only run along the path to a
    /// focused element, so without it the first Tab would reach no handler.
    shell_focus: FocusHandle,
    nav_focus: Vec<FocusHandle>,
    /// The rows of the Settings sidebar: Back, then each page, then About.
    settings_focus: Vec<FocusHandle>,
    /// The view Back returns to from Settings.
    return_to: View,
    /// The view that showed when the two sidebar lists last traded places, so the list on its way
    /// out keeps the row it had marked.
    swapped_from: View,
    /// The Home | Transcribe | Read aloud tabs of the title bar.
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
    notes: Option<Entity<Notes>>,
    /// The open meeting came from History, so closing it goes back there.
    meeting_from_history: bool,
    history: Option<Entity<History>>,
    files: Option<Entity<Files>>,
    voices: Option<Entity<VoiceLibrary>>,
    shortcuts: Option<Entity<Shortcuts>>,
    settings: Option<Entity<Settings>>,
    /// The Settings search as last seen, to tell typing on About from other changes.
    settings_query: String,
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
            settings_focus: (0..settings::SettingsPage::ALL.len() + 2)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            return_to: View::Home,
            swapped_from: View::Home,
            tab_focus: cx.focus_handle().tab_stop(true),
            home: None,
            mic: None,
            models: None,
            devices: None,
            sync: None,
            dictation: None,
            flow_bar: None,
            dictionary: None,
            notes: None,
            meeting_from_history: false,
            history: None,
            files: None,
            voices: None,
            shortcuts: None,
            settings: None,
            settings_query: String::new(),
            about: None,
            updater: None,
            onboarding: None,
            onboarding_shown: false,
            content_scroll: ScrollHandle::new(),
            edge_pull: motion::EdgePull::default(),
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
    /// Onboarding, while it runs, still covers the view.
    pub fn attach_storage(&mut self, storage: Rc<Storage>, cx: &mut Context<Self>) {
        let saved = storage
            .settings
            .get(LAST_VIEW)
            .and_then(|value| value.as_str().and_then(View::from_key))
            // Notes has no list to show and no open meeting after a start.
            .filter(|view| *view != View::Notes);
        if let Some(view) = saved {
            self.select(view, cx);
        }
        self.storage = Some(storage);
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
        cx.observe(&settings, |shell, settings, cx| {
            // About shows the Settings search too: words typed there open the hits in Settings.
            let query = settings.read(cx).query.clone();
            if shell.settings_query != query {
                if shell.active == View::About && !query.trim().is_empty() {
                    shell.select(View::Settings, cx);
                }
                shell.settings_query = query;
            }
            cx.notify();
        })
        .detach();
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
                if shell.return_to == View::Notes {
                    shell.return_to = View::History;
                }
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

    /// A tab of the title bar on Home: `home`, or a mode of the Manual view.
    pub fn open_tab(&mut self, key: &str, cx: &mut Context<Self>) {
        match (files::Mode::from_key(key), self.files.clone()) {
            (Some(mode), Some(files)) => {
                // A refusal is a settings file that cannot be written; the tab still opens.
                let _ = files.update(cx, |files, cx| files.set_mode(mode, cx));
                self.select(View::Manual, cx);
            }
            _ => self.select(View::Home, cx),
        }
    }

    /// Shows the Manual view and repaints when it changes. Show in History opens History on its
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

    /// Shows the voices the user made over Read aloud, in the Manual view and in Settings.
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

    /// Read aloud of the Manual view, when the window gave it a text area.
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

    /// Read aloud again in History: the text goes in Read aloud and plays there.
    fn read_again(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(files) = self.files.clone() else {
            return;
        };
        self.select(View::Manual, cx);
        let text = text.to_owned();
        // As with a drop, the press runs inside the window's own update, which Read aloud
        // needs to fill its text area.
        cx.defer(move |cx| files.update(cx, |files, cx| files.read_text(&text, cx)));
    }

    /// Files dropped anywhere on the window open the Manual view and land there.
    fn dropped(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let Some(files) = self.files.clone() else {
            return;
        };
        self.select(View::Manual, cx);
        let paths = paths.paths().to_vec();
        // The drop runs inside the window's own update, so Read aloud could not reach the
        // window to fill its text area until that ends.
        cx.defer(move |cx| files.update(cx, |files, cx| files.drop_paths(paths, cx)));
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
        if self.active != view {
            if view.in_settings() && !self.active.in_settings() {
                self.return_to = self.active;
            }
            let left = std::mem::replace(&mut self.active, view);
            if left.in_settings() != view.in_settings() {
                self.swapped_from = left;
            }
            self.content_scroll.set_offset(Point::default());
            self.edge_pull = motion::EdgePull::default();
            if let Some(history) = &self.history {
                history.update(cx, |history, _| history.dismiss_report());
            }
            hook::record_event("view", view.key());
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
            if let Some(dictionary) = &self.dictionary {
                dictionary.update(cx, |dictionary, cx| dictionary.dismiss_preview(cx));
            }
            if let Some(read) = self.read_aloud(cx) {
                // A voice model may have downloaded in Models since Read aloud last looked.
                if matches!(view, View::Manual | View::Settings) {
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
            settings.update(cx, |settings, cx| settings.open_page(page, cx));
        }
        cx.notify();
    }

    /// Back in the Settings sidebar: the main sidebar returns with the view Settings was opened
    /// from.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        if self.active.in_settings() {
            self.select(self.return_to, cx);
        }
    }

    /// The page Settings shows, or General before Settings is attached.
    fn settings_page(&self, cx: &App) -> settings::SettingsPage {
        self.settings
            .as_ref()
            .map_or(settings::SettingsPage::General, |s| s.read(cx).page)
    }

    /// Up, Down, Home, End, Enter, Space, and Esc on a row of the Settings sidebar. Row 0 is
    /// Back; row `n` is page `n - 1`; the last row is About.
    fn settings_nav_key(
        &mut self,
        row: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let last = self.settings_focus.len() - 1;
        let focus = |shell: &Self, at: usize, window: &mut Window, cx: &mut Context<Self>| {
            window.focus(&shell.settings_focus[at], cx)
        };
        match event.keystroke.key.as_str() {
            "enter" | "space" => match row.checked_sub(1) {
                None => self.back_by_key(window, cx),
                Some(page) => match settings::SettingsPage::ALL.get(page) {
                    Some(page) => self.open_settings(*page, cx),
                    None => self.select(View::About, cx),
                },
            },
            "escape" => self.back_by_key(window, cx),
            "down" => focus(self, (row + 1).min(last), window, cx),
            "up" => focus(self, row.saturating_sub(1), window, cx),
            "home" => focus(self, 0, window, cx),
            "end" => focus(self, last, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Back from the keyboard: the focus lands on the Settings row of the main sidebar.
    fn back_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.back(cx);
        window.focus(&self.nav_focus[View::Settings.index()], cx);
    }

    /// Focuses the sidebar row at `at`, counted in [`View::SIDEBAR`].
    fn focus_nav(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = View::SIDEBAR.get(at) {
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
        let index = View::SIDEBAR.iter().position(|v| *v == view).unwrap_or(0);
        let last = View::SIDEBAR.len() - 1;
        match event.keystroke.key.as_str() {
            "enter" | "space" => {
                self.select(view, cx);
                // The main sidebar swaps for the Settings one: the focus moves to its page row.
                if view == View::Settings {
                    let page = self.settings_page(cx);
                    let row = 1 + settings::SettingsPage::ALL
                        .iter()
                        .position(|p| *p == page)
                        .unwrap_or(0);
                    window.focus(&self.settings_focus[row], cx);
                }
            }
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
    fn sidebar_app(&self, palette: Palette, cx: &App) -> impl IntoElement + use<> {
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
                gpui_kit::img(crate::assets::APP_ICON)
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
        // The Transcribe and Read aloud tabs are part of Home, an open meeting of History.
        let active = view == self.active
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
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(view, cx)))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            this.nav_key(view, event, window, cx)
        }))
    }

    /// The Settings sidebar: Back, the word Settings, one row per page, and About.
    fn settings_items(
        &self,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let page = (self.active == View::Settings).then(|| self.settings_page(cx));
        let back = nav_row(
            hook::id("sidebar", "back"),
            "Back",
            IconName::ChevronLeft,
            false,
            palette,
            &self.settings_focus[0],
            window,
            cx,
        )
        .text_color(palette.label_secondary)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.back(cx)))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            this.settings_nav_key(0, event, window, cx)
        }));
        let heading = settings_heading(palette)
            .id(hook::id("sidebar", "settings.heading"))
            .test_support()
            .role(Role::Heading)
            .aria_label("Settings");
        let mut items = vec![back.into_any_element(), heading.into_any_element()];
        for (index, each) in settings::SettingsPage::ALL.into_iter().enumerate() {
            let row = nav_row(
                hook::id("sidebar", &format!("settings.{}", each.key())),
                each.title(),
                each.icon(),
                Some(each) == page,
                palette,
                &self.settings_focus[index + 1],
                window,
                cx,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_settings(each, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.settings_nav_key(index + 1, event, window, cx)
            }));
            items.push(row.into_any_element());
        }
        let last = self.settings_focus.len() - 1;
        let about = nav_row(
            hook::id("sidebar", View::About.key()),
            View::About.title(),
            View::About.icon(),
            self.active == View::About,
            palette,
            &self.settings_focus[last],
            window,
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.select(View::About, cx)))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            this.settings_nav_key(last, event, window, cx)
        }));
        items.push(about.into_any_element());
        items
    }

    /// Whether Hushpen can dictate now, at the foot of the sidebar, and the key that starts it
    /// while that key works. Nothing before dictation is attached.
    fn sidebar_status(&self, palette: Palette, cx: &App) -> Option<impl IntoElement + use<>> {
        let dictation = self.dictation.as_ref()?.read(cx);
        let ready = dictation.can_record(cx) && !dictation.no_microphone(cx);
        let status = match dictation.phase(cx) {
            Phase::Listening => "Listening",
            Phase::Transcribing => "Transcribing",
            _ if ready => "Ready to dictate",
            _ => "Not ready to dictate",
        };
        let key = self
            .shortcuts
            .as_ref()
            .map(|shortcuts| shortcuts.read(cx))
            .filter(|shortcuts| {
                ready && dictation.keys_notice(cx).is_none() && shortcuts.is_live(Slot::Hold)
            })
            .map(|shortcuts| format!("Hold {} in any app", shortcuts.display(Slot::Hold)));
        Some(
            div()
                .id(hook::id("sidebar", "status"))
                .test_support()
                .role(Role::Status)
                .aria_label(match &key {
                    Some(key) => format!("{status}. {key}"),
                    None => status.to_owned(),
                })
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::SM + space::XXS))
                .w_full()
                .px(px(space::SM + size::NAV_ITEM_PADDING))
                .pb(px(space::LG))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(size::SIDEBAR_BADGE))
                        .rounded(px(radius::FULL))
                        .bg(palette.group)
                        .border(theme::hairline())
                        .border_color(palette.separator)
                        .child(
                            svg()
                                .path(IconName::Mic.path())
                                .size(px(size::QUIET_ICON))
                                .text_color(palette.label_secondary),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .child(
                            ui::title(palette)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(status),
                        )
                        .children(key.map(|key| ui::secondary(palette).child(key))),
                ),
        )
    }

    /// The list that just left the sidebar, as a picture: no ids, no clicks, no focus. The new
    /// list is in place and answers from the first frame of the swap.
    fn leaving_items(&self, palette: Palette, cx: &App) -> Vec<gpui_kit::Div> {
        let row = |title, icon, active| {
            let row = nav_look(title, icon, active, palette);
            if active {
                row.bg(palette.selection)
            } else {
                row
            }
        };
        if self.active.in_settings() {
            return View::SIDEBAR
                .into_iter()
                .map(|view| row(view.title(), view.icon(), view == View::Settings))
                .collect();
        }
        let about = self.swapped_from == View::About;
        let page = (!about).then(|| self.settings_page(cx));
        let back = nav_look("Back", IconName::ChevronLeft, false, palette)
            .text_color(palette.label_secondary);
        [back, settings_heading(palette)]
            .into_iter()
            .chain(
                settings::SettingsPage::ALL
                    .into_iter()
                    .map(|each| row(each.title(), each.icon(), Some(each) == page)),
            )
            .chain([row(View::About.title(), View::About.icon(), about)])
            .collect()
    }

    fn sidebar(
        &self,
        palette: Palette,
        swap: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let in_settings = self.active.in_settings();
        let items: Vec<AnyElement> = if in_settings {
            self.settings_items(palette, window, cx)
        } else {
            View::SIDEBAR
                .into_iter()
                .map(|view| self.nav_item(view, palette, window, cx).into_any_element())
                .collect()
        };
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
        let column = || {
            div()
                .flex()
                .flex_col()
                .gap(px(space::XXS))
                .px(px(space::SM))
        };
        let list = column().children(items);
        // The two lists trade places along one line: Settings comes from the right as the main
        // list goes left, and Back runs the other way. The old list is gone by half way, so the
        // two never read on top of each other.
        let lists = if swap < 1.0 {
            let from = if in_settings {
                SWAP_TRAVEL
            } else {
                -SWAP_TRAVEL
            };
            let leaving = column()
                .absolute()
                .top_0()
                .left(px(-from * swap))
                .w_full()
                .opacity((1.0 - 2.0 * swap).max(0.0))
                .children(self.leaving_items(palette, cx));
            let list = list
                .opacity(((swap - 0.3) / 0.6).clamp(0.0, 1.0))
                .left(px(from * (1.0 - swap)));
            div().relative().child(leaving).child(list)
        } else {
            div().child(list)
        };
        panel
            .child(self.title_bar(hook::id("sidebar", "top"), cx))
            .child(self.sidebar_app(palette, cx))
            .child(lists)
            .child(div().flex_1())
            .children(self.sidebar_status(palette, cx))
    }
}

/// How far the two sidebar lists travel while they trade places, in pixels.
const SWAP_TRAVEL: f32 = 24.0;

/// How a row of a sidebar looks, without its fill: the icon and the name.
fn nav_look(title: &'static str, icon: IconName, active: bool, palette: Palette) -> gpui_kit::Div {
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
        .font_weight(FontWeight::MEDIUM);
    let tone = if active {
        palette.label
    } else {
        palette.label_secondary
    };
    row.text_color(tone)
        .child(
            svg()
                .path(icon.path())
                .size(px(size::NAV_ICON))
                .flex_none()
                .text_color(tone),
        )
        .child(title)
}

/// The word Settings above the pages in the Settings sidebar.
fn settings_heading(palette: Palette) -> gpui_kit::Div {
    div()
        .px(px(size::NAV_ITEM_PADDING))
        .pt(px(space::XS))
        .pb(px(space::XS))
        .text_token(theme::HEADING)
        .text_color(palette.label)
        .child("Settings")
}

/// One row of a sidebar, filled while `active`. The fill fades from the row that was picked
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
    let row = nav_look(title, icon, active, palette)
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
    /// and has no line under it. Settings puts its search field at the right end, on the same
    /// line. Home and Manual put the Home | Transcribe | Read aloud tabs there. A new title and
    /// new controls fade in where they are, with no travel.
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
        // The Transcribe and Read aloud tabs keep the Home title.
        // Settings names its page; a search shows rows of every page, so it says Settings.
        let page = self
            .settings
            .as_ref()
            .filter(|settings| settings.read(cx).query.trim().is_empty())
            .map(|settings| settings.read(cx).page);
        let (title, subtitle) = if on_home {
            (View::Home.title(), self.active.subtitle())
        } else if let Some(page) = page.filter(|_| self.active == View::Settings) {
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
                View::Settings | View::About => "settings",
                View::Models => "models",
                View::History => "history",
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
            .children(search.map(|search| search.opacity(controls_shown)))
            .children(buttons.map(|buttons| buttons.opacity(controls_shown)))
    }

    /// The search field of the active view, for the right end of the title row: Settings, with
    /// About, Models, and History have one.
    fn search_field(&self, cx: &App) -> Option<AnyElement> {
        match self.active {
            View::History => self
                .history
                .as_ref()
                .map(|history| history::panel::search_field(history, cx).into_any_element()),
            View::Settings | View::About => self
                .settings
                .as_ref()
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
            && self.active == View::Settings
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
            View::Settings | View::About => self.settings.clone().map(|settings| {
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
    /// Cmd+[ (Ctrl+[ on Linux) anywhere in Settings, and Esc with nothing focused, go Back.
    fn find_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.active.in_settings()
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
            View::Settings | View::About => self
                .settings
                .as_ref()
                .and_then(|settings| settings.read(cx).search.clone()),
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
        let body = match (
            &self.mic,
            &self.models,
            &self.dictionary,
            &self.history,
            view,
        ) {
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
            (_, _, _, _, View::Settings) => {
                // Record and the language lead the Dictation page; a search hides them, since
                // they are not rows of the list.
                let on_dictation = self.settings.as_ref().is_some_and(|settings| {
                    let settings = settings.read(cx);
                    settings.query.trim().is_empty()
                        && settings.page == settings::SettingsPage::Dictation
                });
                let mut page = div().flex().flex_col().gap(px(space::XXXL)).w_full();
                if on_dictation && let Some(dictation) = &self.dictation {
                    page = page.child(dictation::panel::render(dictation, shell, cx));
                }
                page.child(match &self.settings {
                    Some(settings) => {
                        let shortcuts = self.shortcuts.as_ref();
                        settings::render(settings, shortcuts, self.dictation.as_ref(), cx)
                            .into_any_element()
                    }
                    None => placeholder(view, palette).into_any_element(),
                })
                .into_any_element()
            }
            (_, _, _, _, View::About) => match &self.about {
                Some(about) => about::render(about, cx).into_any_element(),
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
            .child(if view == View::History && self.history.is_some() {
                // The two sides of History scroll on their own, so the page takes the height.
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
            })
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
                let sheet = self
                    .settings
                    .as_ref()
                    .and_then(|settings| crate::settings::move_sheet(settings, window, cx))
                    // A model with terms can be asked for in any view.
                    .or_else(|| models::access::render(self.models.as_ref()?, window, cx))
                    .or_else(|| {
                        let voices = self
                            .voices
                            .as_ref()
                            .filter(|_| matches!(self.active, View::Manual | View::Settings))?;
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
                let swap = motion::change(
                    hook::id("sidebar", "swap"),
                    self.active.in_settings(),
                    motion::SWAP,
                    window,
                    cx,
                );
                let pull = self.edge_pull.frame(window, cx);
                let (sidebar, content) = ui::covered(sheet.is_some(), || {
                    let sidebar = self.sidebar(palette, swap, window, cx).into_any_element();
                    (
                        sidebar,
                        self.content(&shell, palette, arrival, pull, window, cx)
                            .into_any_element(),
                    )
                });
                frame
                    .relative()
                    .group(DROP_GROUP)
                    .on_drop::<ExternalPaths>(
                        cx.listener(|shell, paths, _, cx| shell.dropped(paths, cx)),
                    )
                    .child(sidebar)
                    .child(content)
                    .children(ui::sheet_leaving(sheet.is_some(), window, cx))
                    .children(sheet)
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

    /// The two sidebar lists trade places slowly, but the new one takes a click from its first
    /// frame, also when the move before it still runs.
    #[gpui_kit::test]
    fn a_second_click_never_waits_for_the_sidebar(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        cx.update(|cx| cx.set_global(motion::tests::Play));
        let active = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.active());
        let row = rect(cx, handle, "sidebar.settings");
        click(cx, handle, "sidebar.settings");
        let start = rect(cx, handle, "sidebar.settings.audio");
        assert_eq!(start.0, row.0 + SWAP_TRAVEL, "the page list starts beside");
        assert!(
            !present(cx, handle, "sidebar.home"),
            "the old list is a picture"
        );
        click(cx, handle, "sidebar.settings.audio");
        assert_eq!(active(cx), View::Settings);
        click(cx, handle, "sidebar.back");
        assert_eq!(active(cx), View::Home);
        click(cx, handle, "sidebar.history");
        assert_eq!(active(cx), View::History);
        cx.executor().advance_clock(motion::SWAP);
        cx.update_window(handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        assert_eq!(rect(cx, handle, "sidebar.settings"), row, "in place");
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
        click(cx, handle, "sidebar.models");
        assert_eq!(storage.settings.get(LAST_VIEW), Some(json!("models")));
        // As at quit.
        storage.settings.flush().unwrap();

        let (next_handle, next) = open_window(cx);
        attach_storage(cx, &next, storage_at(&root));
        assert_eq!(next.read_with(cx, |shell, _| shell.active()), View::Models);
        render(cx, next_handle);
        assert!(present(cx, next_handle, "models.placeholder"));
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
            "Manual is a Home tab"
        );
        assert!(!present(cx, handle, "sidebar.notes"), "Notes has no row");
        for (view, id) in View::SIDEBAR.into_iter().zip([
            "sidebar.home",
            "sidebar.history",
            "sidebar.dictionary",
            "sidebar.models",
            "sidebar.devices",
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
            if view == View::Settings {
                // Settings swaps the sidebar to its pages; Back brings the main list again.
                assert!(!present(cx, handle, "sidebar.home"));
                click(cx, handle, "sidebar.back");
                assert_eq!(
                    shell.read_with(cx, |shell, _| shell.active()),
                    View::Devices,
                    "Back returns to the view before Settings"
                );
            }
        }
    }

    #[gpui_kit::test]
    fn the_settings_sidebar_opens_pages_and_goes_back_by_key(cx: &mut TestAppContext) {
        use crate::settings::SettingsPage;
        let (handle, shell) = open(cx);
        let active = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.active());
        click(cx, handle, "sidebar.history");
        click(cx, handle, "sidebar.settings");
        for page in SettingsPage::ALL {
            let id = format!("sidebar.settings.{}", page.key());
            assert!(
                present(cx, handle, Box::leak(id.into_boxed_str())),
                "{page:?}"
            );
        }
        assert!(present(cx, handle, "sidebar.back"));
        assert!(
            !present(cx, handle, "sidebar.home"),
            "the main list is gone"
        );

        // Escape on a page row goes Back to the view before Settings.
        click(cx, handle, "sidebar.settings.audio");
        press(cx, handle, "escape");
        assert_eq!(active(cx), View::History);
        assert!(present(cx, handle, "sidebar.home"));

        // Down and Up move in the page list; Cmd+[ or Ctrl+[ goes Back from anywhere in it.
        click(cx, handle, "sidebar.settings");
        click(cx, handle, "sidebar.settings.audio");
        press(cx, handle, "down");
        assert!(focused(cx, handle, "sidebar.settings.readAloud"));
        press(cx, handle, "up");
        assert!(focused(cx, handle, "sidebar.settings.audio"));

        let secondary = if cfg!(target_os = "macos") {
            "cmd-["
        } else {
            "ctrl-["
        };
        press(
            cx,
            handle,
            Box::leak(secondary.to_string().into_boxed_str()),
        );
        assert_eq!(active(cx), View::History, "Cmd+[ goes Back");
    }

    #[gpui_kit::test]
    fn about_is_a_row_of_the_settings_sidebar(cx: &mut TestAppContext) {
        let (handle, shell) = open(cx);
        let active = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.active());
        assert!(
            !present(cx, handle, "sidebar.about"),
            "not in the main list"
        );
        click(cx, handle, "sidebar.history");
        click(cx, handle, "sidebar.settings");
        let advanced = rect(cx, handle, "sidebar.settings.advanced");
        let about = rect(cx, handle, "sidebar.about");
        assert_eq!(
            about.1,
            advanced.1 + advanced.3 + space::XXS,
            "the last row"
        );

        click(cx, handle, "sidebar.about");
        assert_eq!(active(cx), View::About);
        assert_eq!(rect(cx, handle, "sidebar.about"), about, "nothing moves");
        click(cx, handle, "sidebar.settings.audio");
        assert_eq!(active(cx), View::Settings, "a page row leaves About");
        click(cx, handle, "sidebar.about");
        click(cx, handle, "sidebar.back");
        assert_eq!(
            active(cx),
            View::History,
            "Back skips the views inside Settings"
        );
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
        press(cx, handle, "end");
        assert!(focused(cx, handle, "sidebar.about"));
        press(cx, handle, "enter");
        assert_eq!(active(cx), View::About);
        press(cx, handle, "escape");
        assert_eq!(
            active(cx),
            View::Dictionary,
            "Esc returns to before Settings"
        );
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
        for view in View::SIDEBAR {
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
