//! The Settings view: six pages of grouped sections that the sidebar swaps to, a search across
//! all of them, the controls that write the settings store, launch at login, and the data
//! folder move.

mod ai;
mod data_folder;
pub mod endpoint;
mod login;
mod panel;
mod prompt;
mod registry;
pub mod search;

use crate::enhance::Tuning;
use crate::hook;
use crate::mic::Mic;
use crate::read_aloud::ReadAloud;
use crate::storage::Storage;
use crate::updater::Updater;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, FocusHandle, Point, ScrollHandle, Window};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

pub use ai::AiParts;
pub(crate) use ai::AiStatus;
pub use data_folder::{MoveState, move_sheet};
use login::LoginCache;
pub use login::LoginToggle;
pub(crate) use panel::{attention, model_controls, quick, render, search_field};

impl gpui_kit::EventEmitter<crate::views::View> for Settings {}
pub(crate) use prompt::render as prompt_sheet;

/// Focus slots in [`Settings::control_focus`], shared with the panel.
pub(crate) mod slots {
    pub const LOGIN: usize = 0;
    pub const HIDDEN: usize = 1;
    pub const SOUNDS: usize = 3;
    pub const CUE_VOLUME: usize = 4;
    pub const MAX_MINUTES: usize = 5;
    pub const RULES: usize = 6;
    pub const SPOKEN_PUNCTUATION: usize = 7;
    pub const AI_CLEANUP: usize = 8;
    pub const AI_PROVIDER: usize = 9;
    pub const AI_MODEL: usize = 10;
    pub const AI_DOWNLOAD: usize = 11;
    pub const ENDPOINT_PRESET: usize = 12;
    pub const ENDPOINT_KEY_CLEAR: usize = 13;
    pub const ENDPOINT_TEST: usize = 14;
    pub const GPU: usize = 15;
    pub const THREADS: usize = 16;
    pub const FLOWBAR: usize = 17;
    pub const FLOWBAR_IDLE: usize = 18;
    pub const POSITION: usize = 19;
    pub const CHANGE_FOLDER: usize = 20;
    pub const RETENTION: usize = 21;
    pub const UPDATES_CHECK: usize = 22;
    pub const UPDATES_AUTO: usize = 23;
    pub const UPDATES_NOW: usize = 24;
    pub const UPDATES_NOTES: usize = 25;
    pub const SEARCH_CLEAR: usize = 26;
    pub const INPUT_GAIN: usize = 27;
    pub const ENHANCE: usize = 28;
    pub const ENHANCE_ADJUST: usize = 29;
    pub const MUTE_OUTPUT: usize = 30;
    pub const IDLE_POLICY: usize = 31;
    pub const IDLE_MINUTES: usize = 32;
    pub const PROFILE: usize = 33;
    pub const PROMPT: usize = 34;
    pub const SHARE_USAGE: usize = 35;
    pub const LOAD_BEFORE_SPEAK: usize = 36;
    /// The button of a notice about a missing permission; a page shows one at most.
    pub const PERMISSIONS: usize = 37;
    pub const ADVANCED: usize = 38;
    pub const CLEANUP_SOURCE: usize = 39;
    pub const NOTES: usize = 40;
    pub const MEETINGS: usize = 41;
    pub const MEETINGS_IGNORED: usize = 42;
    /// The button of the notice about the last change.
    pub const NOTICE: usize = 43;
    pub const QUICK_MODEL: usize = 44;
    pub const WINDOW_SIZE: usize = 45;
    pub const COUNT: usize = 46;
    /// The options of the open picker. One picker is open at a time, so they share a pool.
    pub const OPTIONS: usize = 12;
}

/// The page Settings showed last, so the next visit opens on it.
pub const LAST_PAGE: &str = "ui.lastSettingsPage";

/// The pages of Settings. The sidebar swaps to them while Settings is open (D-26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Dictation,
    Shortcuts,
    Audio,
    ReadAloud,
    Cleanup,
    Permissions,
    Advanced,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 8] = [
        SettingsPage::General,
        SettingsPage::Dictation,
        SettingsPage::Shortcuts,
        SettingsPage::Audio,
        SettingsPage::ReadAloud,
        SettingsPage::Cleanup,
        SettingsPage::Permissions,
        SettingsPage::Advanced,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SettingsPage::General => "General",
            SettingsPage::Dictation => "Dictation",
            SettingsPage::Shortcuts => "Shortcuts",
            SettingsPage::Audio => "Audio",
            SettingsPage::ReadAloud => "Read aloud",
            SettingsPage::Cleanup => "Cleanup",
            SettingsPage::Permissions => "Permissions",
            SettingsPage::Advanced => "Advanced",
        }
    }

    /// The few words beside the title that say what the page is for.
    pub fn subtitle(self) -> &'static str {
        match self {
            SettingsPage::General => "How Hushpen starts, shows and updates",
            SettingsPage::Dictation => "What happens when you talk",
            SettingsPage::Shortcuts => "The keys that work in any app",
            SettingsPage::Audio => "Your microphone and the sounds",
            SettingsPage::ReadAloud => "The voice that reads your text",
            SettingsPage::Cleanup => "How your text is fixed",
            SettingsPage::Permissions => "What your system lets Hushpen do",
            SettingsPage::Advanced => "The engine and your files",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            SettingsPage::General => "general",
            SettingsPage::Dictation => "dictation",
            SettingsPage::Shortcuts => "shortcuts",
            SettingsPage::Audio => "audio",
            SettingsPage::ReadAloud => "readAloud",
            SettingsPage::Cleanup => "cleanup",
            SettingsPage::Permissions => "permissions",
            SettingsPage::Advanced => "advanced",
        }
    }

    pub fn from_key(key: &str) -> Option<SettingsPage> {
        Self::ALL.into_iter().find(|page| page.key() == key)
    }

    pub fn icon(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName;
        match self {
            SettingsPage::General => IconName::ToggleLeft,
            SettingsPage::Dictation => IconName::AudioWaveform,
            SettingsPage::Shortcuts => IconName::Keyboard,
            SettingsPage::Audio => IconName::Volume2,
            SettingsPage::ReadAloud => IconName::AudioLines,
            SettingsPage::Cleanup => IconName::Type,
            SettingsPage::Permissions => IconName::ShieldCheck,
            SettingsPage::Advanced => IconName::SlidersHorizontal,
        }
    }
}

/// The sections of Settings, in page order. Each has a heading above its group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    FlowBar,
    Updates,
    Recording,
    Shortcuts,
    Audio,
    ReadAloud,
    Cleanup,
    Engine,
    Storage,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::General,
        Section::FlowBar,
        Section::Updates,
        Section::Recording,
        Section::Shortcuts,
        Section::Audio,
        Section::ReadAloud,
        Section::Cleanup,
        Section::Engine,
        Section::Storage,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::FlowBar => "Dictation bar",
            Section::Updates => "Updates",
            Section::Recording => "Recording",
            Section::Shortcuts => "Shortcuts",
            Section::Audio => "Audio",
            Section::ReadAloud => "Read aloud",
            Section::Cleanup => "Cleanup",
            Section::Engine => "Speech engine",
            Section::Storage => "Storage",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::FlowBar => "flowbar",
            Section::Updates => "updates",
            Section::Recording => "recording",
            Section::Shortcuts => "shortcuts",
            Section::Audio => "audio",
            Section::ReadAloud => "readAloud",
            Section::Cleanup => "cleanup",
            Section::Engine => "engine",
            Section::Storage => "storage",
        }
    }

    pub fn page(self) -> SettingsPage {
        match self {
            Section::General | Section::FlowBar | Section::Updates => SettingsPage::General,
            Section::Recording => SettingsPage::Dictation,
            Section::Shortcuts => SettingsPage::Shortcuts,
            Section::Audio => SettingsPage::Audio,
            Section::ReadAloud => SettingsPage::ReadAloud,
            Section::Cleanup => SettingsPage::Cleanup,
            Section::Engine | Section::Storage => SettingsPage::Advanced,
        }
    }

    /// The one line of help under the group.
    pub fn footer(self) -> Option<&'static str> {
        match self {
            Section::Shortcuts => Some("Click a shortcut, then press the keys. Esc cancels."),
            Section::ReadAloud => Some(
                "The read-aloud shortcut and the Read aloud tab on Home use this voice. All voice \
                 models run on this computer.",
            ),
            Section::Cleanup => None,
            Section::Engine => Some("GPU and thread changes reload the speech model."),
            Section::FlowBar => {
                Some("Dragging the bar overrides the position until you pick again.")
            }
            _ => None,
        }
    }
}

pub struct Settings {
    pub(crate) storage: Rc<Storage>,
    pub(crate) mic: Entity<Mic>,
    pub(crate) permissions: Option<Entity<crate::onboarding::Onboarding>>,
    login: Option<Arc<dyn LoginToggle>>,
    login_cache: LoginCache,
    default_data_dir: PathBuf,
    /// The open picker, if any, named by the hook id of its trigger, such as `audio.mic`.
    pub(crate) picker: Option<&'static str>,
    pub(crate) move_state: MoveState,
    pub(crate) notice: Option<String>,
    /// What a finished move does. Tests record it instead of restarting.
    pub(crate) restart: Restart,
    pub(crate) control_focus: Vec<FocusHandle>,
    pub(crate) option_focus: Vec<FocusHandle>,
    /// What the search field holds. It is never saved.
    pub(crate) query: String,
    pub(crate) search: Option<Entity<InputState>>,
    /// The page the sidebar picked. A search shows the matching rows of every page.
    pub(crate) page: SettingsPage,
    /// The row a search hit opened, which the next frame scrolls into view.
    pub(crate) reveal: Option<search::RowId>,
    /// The scroll position of the content pane, which a new query puts back at the top.
    scroll: Option<ScrollHandle>,
    ai: Option<AiParts>,
    ai_loading: bool,
    pub(crate) endpoint: Option<Entity<endpoint::EndpointForm>>,
    pub(crate) updater: Option<Entity<Updater>>,
    /// The audio enhance sheet, which the Audio enhance row opens.
    pub(crate) tuning: Option<Entity<Tuning>>,
    /// The Kokoro voice, its blend, and the speed, which the Read aloud page sets.
    pub(crate) read_aloud: Option<Entity<ReadAloud>>,
    /// The prompt sheet, which the Prompt row of Cleanup opens.
    pub(crate) prompt: prompt::PromptSheet,
    in_flight: Option<InFlight>,
    move_progress: Arc<hushpen_store::data_move::Progress>,
    /// The move sheet's focus trap and Stop button.
    move_focus: [FocusHandle; 2],
}

/// How the app hands over to a fresh copy after the move.
pub type Restart = Rc<
    dyn Fn(&mut App, &std::path::Path, &std::path::Path, &std::path::Path) -> std::io::Result<()>,
>;

/// Whether a transcription is running: a dictation after the microphone stopped, or a file
/// import. A data folder move waits for it, so no history row lands after the old
/// `history.db` is gone.
pub type InFlight = Rc<dyn Fn(&App) -> bool>;

pub struct Parts {
    pub storage: Rc<Storage>,
    pub mic: Entity<Mic>,
    pub login: Option<Arc<dyn LoginToggle>>,
    /// Where the pointer file lives. Defaults to the system's default data
    /// folder; tests pass a folder of their own.
    pub default_data_dir: Option<PathBuf>,
    /// Defaults to [`restart_into`]; tests inject a recorder.
    pub restart: Option<Restart>,
}

impl Settings {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        let Parts {
            storage,
            mic,
            login,
            default_data_dir,
            restart,
        } = parts;
        cx.observe(&mic, |_, _, cx| cx.notify()).detach();
        let page = storage
            .settings
            .get(LAST_PAGE)
            .and_then(|value| value.as_str().and_then(SettingsPage::from_key))
            .unwrap_or(SettingsPage::General);
        let prompt = prompt::PromptSheet::new(
            crate::ai_cleanup::profiles(&storage).map(|tuned| tuned.profile),
            cx,
        );
        let profile_count = prompt.card_focus.len();
        let mut me = Self {
            page,
            reveal: None,
            storage,
            mic,
            permissions: None,
            login,
            login_cache: LoginCache::default(),
            default_data_dir: default_data_dir
                .unwrap_or_else(hushpen_store::data_dir::resolve_from_env),
            picker: None,
            move_state: MoveState::Idle,
            notice: None,
            restart: restart.unwrap_or_else(|| Rc::new(data_folder::restart_into)),
            control_focus: (0..slots::COUNT)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            option_focus: (0..slots::OPTIONS.max(profile_count))
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            query: String::new(),
            search: None,
            scroll: None,
            ai: None,
            ai_loading: false,
            endpoint: None,
            updater: None,
            tuning: None,
            read_aloud: None,
            prompt,
            in_flight: None,
            move_progress: Default::default(),
            move_focus: [cx.focus_handle(), cx.focus_handle().tab_stop(true)],
        };
        me.refresh_login(cx);
        me
    }

    /// Shares the live permission checks and actions with onboarding.
    pub fn attach_permissions(
        &mut self,
        permissions: Entity<crate::onboarding::Onboarding>,
        cx: &mut Context<Self>,
    ) {
        cx.observe(&permissions, |_, _, cx| cx.notify()).detach();
        self.permissions = Some(permissions);
    }

    /// Shows the update check in Settings > Updates and repaints when it changes.
    pub fn attach_updater(&mut self, updater: Entity<Updater>, cx: &mut Context<Self>) {
        cx.observe(&updater, |_, _, cx| cx.notify()).detach();
        self.updater = Some(updater);
    }

    pub fn toggle_update_check(&mut self, cx: &mut Context<Self>) {
        self.flip("updates.check", cx);
        self.updates_changed(cx);
    }

    pub fn toggle_auto_install(&mut self, cx: &mut Context<Self>) {
        self.flip("updates.autoInstall", cx);
        self.updates_changed(cx);
    }

    pub fn toggle_share_usage(&mut self, cx: &mut Context<Self>) {
        self.flip(crate::updater::SHARE_USAGE, cx);
    }

    fn updates_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(updater) = self.updater.clone() {
            updater.update(cx, |updater, cx| updater.settings_changed(cx));
        }
    }

    /// Connects the audio enhance sheet to the Audio enhance row.
    pub fn attach_tuning(&mut self, tuning: Entity<Tuning>, cx: &mut Context<Self>) {
        cx.observe(&tuning, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&tuning, |_, _, view: &crate::views::View, cx| {
            cx.emit(*view)
        })
        .detach();
        self.tuning = Some(tuning);
    }

    /// Connects the Read aloud page to the voice the Manual view reads with.
    pub fn attach_read_aloud(&mut self, read: Entity<ReadAloud>, cx: &mut Context<Self>) {
        cx.observe(&read, |_, _, cx| cx.notify()).detach();
        self.read_aloud = Some(read);
    }

    /// Tells Settings how to see a running transcription.
    pub fn attach_in_flight(&mut self, in_flight: InFlight) {
        self.in_flight = Some(in_flight);
    }

    /// Connects the endpoint rows of Cleanup. Their fields need a window, so the form is built
    /// by the caller.
    pub fn attach_endpoint(
        &mut self,
        form: Entity<endpoint::EndpointForm>,
        cx: &mut Context<Self>,
    ) {
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        self.endpoint = Some(form);
    }

    pub fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            cx.notify();
        }
    }

    /// The Settings view opened: re-read launch at login from the system, so
    /// a login item removed by hand shows as off.
    pub fn opened(&mut self, cx: &mut Context<Self>) {
        self.refresh_login(cx);
        cx.notify();
    }

    /// The user came back to Hushpen, often from System Settings > Login Items: read launch at
    /// login again.
    pub fn app_activated(&mut self, cx: &mut Context<Self>) {
        self.refresh_login(cx);
    }

    /// Builds the search field of the toolbar. It needs a window, so the caller attaches it.
    pub fn attach_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        cx.subscribe_in(&search, window, |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                this.set_query(value, cx);
            }
        })
        .detach();
        self.search = Some(search);
        // Test launches only: a background screenshot cannot scroll, so it searches for the rows.
        if let Ok(query) = std::env::var("HUSHPEN_TEST_SEARCH") {
            self.search_for(&query, window, cx);
        }
    }

    /// Shares the scroll position of the content pane, so a new query starts at the top.
    pub fn use_scroll(&mut self, scroll: ScrollHandle) {
        self.scroll = Some(scroll);
    }

    /// Shows only the rows that match `query`; an empty one shows every row.
    pub fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query = query;
        self.picker = None;
        if let Some(scroll) = &self.scroll {
            scroll.set_offset(Point::default());
        }
        hook::record_event("settings", "search");
        cx.notify();
    }

    /// Shows `page` from its top and saves it for the next visit.
    pub fn open_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.picker = None;
        self.reveal = None;
        if self.page == page {
            return;
        }
        self.page = page;
        if let Some(scroll) = &self.scroll {
            scroll.set_offset(Point::default());
        }
        hook::record_event("settings_page", page.key());
        if let Err(error) = self
            .storage
            .settings
            .set_internal_later(LAST_PAGE, json!(page.key()))
        {
            log::warn!("could not save the settings page: {error}");
        }
        cx.notify();
    }

    /// Opens or folds the Advanced rows of the page.
    pub fn toggle_advanced(&mut self, cx: &mut Context<Self>) {
        self.storage.toggle_advanced(self.page.key());
        cx.notify();
    }

    /// A search hit: clears the search, opens the page of `row`, and scrolls the row into view.
    pub fn open_hit(&mut self, row: search::RowId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(meta) = search::ROWS.iter().find(|meta| meta.id == row) else {
            return;
        };
        self.search_for("", window, cx);
        if let Some(view) = row.destination() {
            if view == crate::views::View::Models
                && let Some(ai) = &self.ai
            {
                ai.models.update(cx, |models, cx| {
                    models.pick_device(hushpen_core::remote::THIS_COMPUTER, cx);
                    models.clear_search(window, cx);
                });
            }
            cx.emit(view);
            // The idle controls follow the catalog. Wait for the view change to reset the
            // shared scroll handle before jumping to the matching section.
            if view == crate::views::View::Models
                && let Some(scroll) = self.scroll.clone()
            {
                cx.defer(move |_| scroll.scroll_to_bottom());
            }
            return;
        }
        self.open_page(meta.section.page(), cx);
        if row.advanced() && !self.storage.advanced_open(self.page.key()) {
            self.toggle_advanced(cx);
        }
        // The language leads its page, above the list this scrolls to.
        self.reveal = (row != search::RowId::Language).then_some(row);
        cx.notify();
    }

    /// Enter in the search field opens the first row the query found. False when none did.
    pub fn open_first_hit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.query.trim().is_empty() {
            return false;
        }
        match search::visible(&self.query).first() {
            Some(row) => {
                self.open_hit(*row, window, cx);
                true
            }
            None => false,
        }
    }

    /// The revealed row was laid out at `row`: scroll the pane so it shows with room above it.
    pub(crate) fn reveal_at(&mut self, row: gpui_kit::Bounds<gpui_kit::Pixels>) {
        self.reveal = None;
        let Some(scroll) = &self.scroll else {
            return;
        };
        let view = scroll.bounds();
        if row.top() >= view.top() && row.bottom() <= view.bottom() {
            return;
        }
        let offset = scroll.offset();
        let margin = gpui_kit::px(crate::theme::space::XXL);
        let target = offset.y - (row.top() - view.top() - margin);
        let lowest = -scroll.max_offset().y;
        scroll.set_offset(Point::new(
            offset.x,
            target.min(gpui_kit::px(0.0)).max(lowest),
        ));
    }

    /// Types `query` into the search field like a user does.
    pub fn search_for(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = &self.search {
            search.update(cx, |input, cx| {
                input.set_value(query.to_owned(), window, cx)
            });
        }
        self.set_query(query.to_owned(), cx);
    }

    /// Esc in the search field: clears a query and says so. With nothing typed it returns false,
    /// and the caller moves the focus away.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.query.is_empty() {
            return false;
        }
        self.search_for("", window, cx);
        true
    }

    pub fn toggle_picker(&mut self, picker: &'static str, cx: &mut Context<Self>) {
        self.picker = match self.picker {
            Some(open) if open == picker => None,
            _ => Some(picker),
        };
        cx.notify();
    }

    /// `hookctl state` section `settings_view`: the query, the registry rows it matches (a row
    /// that does not apply, such as an endpoint field while AI cleanup runs here, draws nothing)
    /// and their sections in page order, the move, and launch at login as the system has it. The
    /// hook module wires it once the hook is attached.
    pub fn hook_state_json(&self, cx: &gpui_kit::App) -> Value {
        let shown: Vec<&search::RowMeta> = search::visible(&self.query)
            .into_iter()
            .filter_map(|id| search::ROWS.iter().find(|meta| meta.id == id))
            .collect();
        let mut sections: Vec<&str> = shown.iter().map(|meta| meta.section.key()).collect();
        sections.dedup();
        json!({
            "page": self.page.key(),
            "query": self.query,
            "rows": shown.iter().map(|meta| meta.key).collect::<Vec<_>>(),
            "sections": sections,
            "ai": {
                "enabled": self.stored_bool("cleanup.llm.enabled"),
                "provider": self.ai_provider(),
                "endpoint": self.endpoint.as_ref().map(|form| form.read(cx).hook_state_json(cx)),
                "model": self.ai_model().map(|model| model.id),
                "offered": self.ai_offered().into_iter().map(|model| model.id).collect::<Vec<_>>(),
                "status": self.ai_status(cx).map(AiStatus::key),
            },
            "profile": self.profile_state_json(cx),
            "launch_at_login": self.launch_at_login(),
            "data_folder": self.storage.data.root().display().to_string(),
            "move": match &self.move_state {
                MoveState::Idle => json!({"state": "idle"}),
                MoveState::Choosing => json!({"state": "choosing"}),
                MoveState::Moving => json!({"state": "moving"}),
                MoveState::Failed(code) => json!({"state": "failed", "error": code}),
                MoveState::Restarting => json!({"state": "restarting"}),
            },
        })
    }
}

#[cfg(test)]
mod endpoint_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod prompt_tests;
#[cfg(test)]
mod quick_tests;
#[cfg(test)]
mod tests;
