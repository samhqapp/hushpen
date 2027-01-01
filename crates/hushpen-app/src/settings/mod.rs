//! The Settings view: General with the settings people change most, the pages it leads to, a
//! search across all of them, the controls that write the settings store, launch at login, and
//! the data folder move.

mod ai;
mod data_folder;
pub mod endpoint;
mod login;
mod pages;
mod panel;
mod prompt;
mod registry;
pub mod search;

use crate::enhance::Tuning;
use crate::hook;
use crate::mic::Mic;
use crate::motion;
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
pub use pages::{Place, Section, SettingsPage};
#[cfg(test)]
pub(crate) use panel::reading_rows;
pub(crate) use panel::{
    Around, attention, hits, model_controls, quick, reading, render, search_field,
};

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
    /// The top edge of the small screen; the bottom one is `POSITION_BOTTOM`.
    pub const POSITION_TOP: usize = 19;
    pub const CHANGE_FOLDER: usize = 20;
    pub const RETENTION: usize = 21;
    pub const UPDATES_CHECK: usize = 22;
    pub const UPDATES_AUTO: usize = 23;
    pub const UPDATES_NOW: usize = 24;
    pub const UPDATES_NOTES: usize = 25;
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
    /// The row that opens a fold; a page has one at most.
    pub const FOLD: usize = 38;
    pub const CLEANUP_SOURCE: usize = 39;
    pub const NOTES: usize = 40;
    pub const MEETINGS: usize = 41;
    pub const MEETINGS_IGNORED: usize = 42;
    /// The button of the notice about the last change.
    pub const NOTICE: usize = 43;
    pub const QUICK_MODEL: usize = 44;
    pub const WINDOW_SIZE: usize = 45;
    pub const POSITION_BOTTOM: usize = 46;
    /// Off, Bottom or Top, on General.
    pub const BAR: usize = 47;
    pub const ABOUT: usize = 48;
    /// The button that goes back to General.
    pub const BACK: usize = 49;
    /// The five steps of the path, then the ten rows of All other settings.
    pub const PATH: usize = 50;
    pub const LIST: usize = 55;
    /// The button of the line under the path that fixes a step.
    pub const PATH_FIX: usize = 65;
    /// The switch of Agents in the list.
    pub const AGENTS: usize = 66;
    pub const COUNT: usize = 67;
    /// The options of the open picker. One picker is open at a time, so they share a pool.
    pub const OPTIONS: usize = 12;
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
    /// The query was dropped without a window, so the field still shows it.
    empty_field: bool,
    /// The page on screen. A search lists the matching rows of every page.
    pub(crate) page: SettingsPage,
    /// The row a search hit opened, which the next frame scrolls into view.
    pub(crate) reveal: Option<search::RowId>,
    /// The same row, tinted for a moment. The number tells one visit from the next.
    pub(crate) flash: Option<(search::RowId, usize)>,
    /// How strong that tint is in this frame, from 1 to 0. The shell sets it, since the row can
    /// be in any of the views of Settings.
    pub(crate) flash_at: f32,
    /// The next frame scrolls the search field of General into view.
    pub(crate) reveal_field: bool,
    /// One for each hit of the last search.
    pub(crate) hit_focus: Vec<FocusHandle>,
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
        let prompt = prompt::PromptSheet::new(
            crate::ai_cleanup::profiles(&storage).map(|tuned| tuned.profile),
            cx,
        );
        let profile_count = prompt.card_focus.len();
        let mut me = Self {
            page: SettingsPage::General,
            reveal: None,
            flash: None,
            flash_at: 0.0,
            reveal_field: false,
            // Every setting can be a hit at once, and so can the permissions after them.
            hit_focus: (0..search::ROWS.len() + 8)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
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
            empty_field: false,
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

    /// Opens or closes the address for the other tools on this computer.
    pub fn toggle_agents(&mut self, cx: &mut Context<Self>) {
        self.flip(crate::agents_page::ENABLED, cx);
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

    /// Connects the Read aloud page to the voice Talk back reads with.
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
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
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

    /// Lists the rows that match `query`; an empty one shows the page again.
    pub fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query = query;
        self.picker = None;
        // On General the hits come under the field, so the page stays where it is.
        if let Some(scroll) = self
            .scroll
            .as_ref()
            .filter(|_| self.page != SettingsPage::General)
        {
            scroll.set_offset(Point::default());
        }
        hook::record_event("settings", "search");
        cx.notify();
    }

    /// Forgets the search, such as when a page opens. The field shows it in its next frame.
    pub(crate) fn drop_query(&mut self, cx: &mut Context<Self>) {
        if !self.query.is_empty() {
            self.query.clear();
            self.empty_field = true;
            cx.notify();
        }
    }

    /// What each frame of the window needs before it draws: the field without a dropped query,
    /// and how strong the tint of the row a search opened still is.
    pub(crate) fn before_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        /// The part of its time the tint stays full, before it fades.
        const HOLD: f32 = 0.8;
        if std::mem::take(&mut self.empty_field)
            && let Some(search) = &self.search
        {
            search.update(cx, |input, cx| input.set_value(String::new(), window, cx));
        }
        let id = hook::id("settings", "flash");
        let at = motion::change(id, self.flash, motion::FLASH, window, cx);
        self.flash_at = match self.flash {
            Some(_) => ((1.0 - at) / (1.0 - HOLD)).min(1.0),
            None => 0.0,
        };
    }

    /// Opens a page of Settings, or the view that opens from it, from any view.
    pub fn open_place(&mut self, place: Place, cx: &mut Context<Self>) {
        self.drop_query(cx);
        match place {
            Place::Page(page) => {
                self.open_page(page, cx);
                cx.emit(crate::views::View::Settings);
            }
            Place::View(view) => cx.emit(view),
        }
    }

    /// Shows `page` from its top.
    pub fn open_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.picker = None;
        self.reveal = None;
        self.flash = None;
        if self.page == page {
            return;
        }
        self.page = page;
        if let Some(scroll) = &self.scroll {
            scroll.set_offset(Point::default());
        }
        hook::record_event("settings_page", page.key());
        cx.notify();
    }

    /// Opens or folds the rows few people change, on the page or view `key`.
    pub fn toggle_fold(&mut self, key: &str, cx: &mut Context<Self>) {
        self.storage.toggle_advanced(key);
        cx.notify();
    }

    /// A search hit: clears the search, opens the page of `row`, scrolls the row into view and
    /// tints it for a moment.
    pub fn open_hit(&mut self, row: search::RowId, window: &mut Window, cx: &mut Context<Self>) {
        self.search_for("", window, cx);
        let place = row.place();
        if row.folded() && !self.storage.advanced_open(place.key()) {
            self.toggle_fold(place.key(), cx);
        }
        let visit = self.flash.map_or(0, |(_, visit)| visit + 1);
        if place == Place::View(crate::views::View::Models)
            && let Some(ai) = &self.ai
        {
            ai.models.update(cx, |models, cx| {
                models.pick_device(hushpen_core::remote::THIS_COMPUTER, cx);
                models.clear_search(window, cx);
            });
        }
        self.open_place(place, cx);
        // The model in use leads the page of the models.
        if row == search::RowId::SpeechModel {
            return;
        }
        // The button of a profile is in the list of the profiles.
        let row = if row == search::RowId::Prompt {
            search::RowId::Profile
        } else {
            row
        };
        self.reveal = Some(row);
        self.flash = Some((row, visit));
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
            None if !self.permission_hits(cx).is_empty() => {
                self.search_for("", window, cx);
                self.open_place(Place::Page(SettingsPage::Permissions), cx);
                true
            }
            None => false,
        }
    }

    /// The revealed row was laid out at `row`: scroll the pane so it shows with room above it.
    pub(crate) fn reveal_at(&mut self, row: gpui_kit::Bounds<gpui_kit::Pixels>) {
        self.reveal = None;
        self.reveal_field = false;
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

    /// The permission checks the search finds, by their key and title. They come after the
    /// settings, and only while there is a search.
    pub(crate) fn permission_hits(&self, cx: &App) -> Vec<(&'static str, &'static str)> {
        let query = self.query.to_lowercase();
        let Some(permissions) = self
            .permissions
            .as_ref()
            .filter(|_| !query.trim().is_empty())
        else {
            return Vec::new();
        };
        permissions
            .read(cx)
            .rows(cx)
            .into_iter()
            .filter(|check| {
                let text = format!("permissions capabilities access {}", check.title);
                let (text, detail) = (text.to_lowercase(), check.detail.to_lowercase());
                query
                    .split_whitespace()
                    .all(|word| text.contains(word) || detail.contains(word))
            })
            .map(|check| (check.id.key(), check.title))
            .collect()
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
