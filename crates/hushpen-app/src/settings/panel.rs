//! The Settings view (D-26): General, with the path of a dictation, the settings people change
//! most sorted by the problem they solve, and the way to every other page; then those pages, each
//! a few cards of rows. A search lists the rows that match and leads to them. Every control has a
//! stable hook id: `settings.<name>`.

mod audio;
pub(super) mod cleanup;
mod endpoint;
mod engine;
mod example;
mod flow_bar;
mod general;
mod notes;
mod path;
mod quick;
mod reading;
mod screen;
mod shortcuts;
mod storage;
mod updates;

use super::search::{self, ROWS, RowId};
use super::{Place, Section, Settings, SettingsPage, slots};
use crate::dictation::Dictation;
use crate::hook;
use crate::shell::Shell;
use crate::shortcuts::Shortcuts;
use crate::theme::{self, Palette, SECONDARY, StyledType as _, TOOLBAR_TITLE, radius, size, space};
use crate::ui::{self, Kind, ListRow, Notice};
use crate::views::View;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Role, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};
use hushpen_core::os::Os;
use hushpen_core::shortcut::Slot;
pub(crate) use quick::{attention, quick};
pub(crate) use reading::reading;
#[cfg(test)]
pub(crate) use reading::reading_rows;
use std::rc::Rc;

/// The parts of the app the pages show rows of, and the room they have.
pub(crate) struct Around<'a> {
    pub shell: &'a Entity<Shell>,
    pub shortcuts: Option<&'a Entity<Shortcuts>>,
    pub dictation: Option<&'a Entity<Dictation>>,
    /// The page has room for two columns of cards.
    pub wide: bool,
}

/// How a row looks on the page that draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// On its own page: the name with one line of help.
    Full,
    /// On General: the name alone.
    Short,
    /// In Quick settings on Home: the name alone, in the secondary color.
    Quick,
}

/// What a row builder reads: the colors, the view, and the focus handles of its controls.
pub(super) struct Page {
    pub(super) palette: Palette,
    pub(super) settings: Entity<Settings>,
    shortcuts: Option<Entity<Shortcuts>>,
    dictation: Option<Entity<Dictation>>,
    focus: Vec<FocusHandle>,
    options: Vec<FocusHandle>,
    look: Look,
    wide: bool,
    /// How wide a pop-up button may be, where a row has less room than a page.
    most: Option<f32>,
    /// The field of a shortcut stands under its name, in a card too narrow for both.
    stacked: bool,
}

/// A change a control makes to the view.
type Act = fn(&mut Settings, &mut Context<Settings>);

/// One option of a picker: the value it stores, its label, and whether it is the current one.
type Choice = (String, String, bool);

/// The widest pop-up button in a card of two columns, so its name and help keep their room.
const COLUMN_POP_UP: f32 = 190.0;

impl Page {
    fn new(
        settings: &Entity<Settings>,
        shortcuts: Option<&Entity<Shortcuts>>,
        dictation: Option<&Entity<Dictation>>,
        cx: &App,
    ) -> Self {
        let me = settings.read(cx);
        Self {
            palette: theme::palette(cx),
            settings: settings.clone(),
            shortcuts: shortcuts.cloned(),
            dictation: dictation.cloned(),
            focus: me.control_focus.clone(),
            options: me.option_focus.clone(),
            look: Look::Full,
            wide: false,
            most: None,
            stacked: false,
        }
    }

    /// The row `id`: a title with its help, or the title alone where the page shows no help.
    fn labeled(
        &self,
        id: SharedString,
        title: &'static str,
        detail: &str,
        trailing: impl IntoElement,
    ) -> AnyElement {
        match self.look {
            Look::Full => {
                let detail = (!detail.is_empty()).then(|| detail.to_owned());
                ui::labeled_row(self.palette, id, title, detail, trailing)
            }
            Look::Short => ui::short_row(self.palette, id, title, trailing),
            Look::Quick => ui::card_row(self.palette, id, title, trailing),
        }
    }

    /// The row `id` with a help whose words are fixed, such as what happens to a recording. It runs
    /// under the name and the control, and takes the lines it needs.
    fn stacked(
        &self,
        id: SharedString,
        title: &'static str,
        detail: &str,
        trailing: impl IntoElement,
    ) -> AnyElement {
        if self.look == Look::Full {
            return ui::stacked_row(self.palette, id, title, detail.to_owned(), trailing);
        }
        self.labeled(id, title, detail, trailing)
    }

    /// Runs `act` on the view.
    fn act(&self, act: Act) -> impl Fn(&mut App) + 'static {
        let settings = self.settings.clone();
        move |cx| settings.update(cx, act)
    }

    /// A row with a switch, under `settings.<name>`.
    fn toggle(
        &self,
        name: &str,
        title: &'static str,
        detail: &str,
        on: bool,
        slot: usize,
        act: Act,
    ) -> AnyElement {
        let (id, act) = (settings_id(name), self.act(act));
        let focus = &self.focus[slot];
        self.labeled(
            format!("{id}.row").into(),
            title,
            detail,
            ui::switch(self.palette, id, title, on, true, focus, move |_, cx| {
                act(cx)
            }),
        )
    }

    /// A row with a pop-up button for the picker `name`, with `menu` while it is open.
    fn menu(
        &self,
        name: &'static str,
        title: &'static str,
        detail: &str,
        current: String,
        slot: usize,
        menu: Option<ui::Menu>,
    ) -> AnyElement {
        let button = self.menu_button(name, title, current, slot, menu);
        self.labeled(settings_id(&format!("{name}.row")), title, detail, button)
    }

    /// The same with its help under the name and the button, as in [`Self::stacked`].
    fn long_menu(
        &self,
        name: &'static str,
        title: &'static str,
        detail: &str,
        current: String,
        slot: usize,
        menu: Option<ui::Menu>,
    ) -> AnyElement {
        let button = self.menu_button(name, title, current, slot, menu);
        self.stacked(settings_id(&format!("{name}.row")), title, detail, button)
    }

    fn menu_button(
        &self,
        name: &'static str,
        title: &'static str,
        current: String,
        slot: usize,
        menu: Option<ui::Menu>,
    ) -> AnyElement {
        let settings = self.settings.clone();
        let button = ui::PopUp {
            id: settings_id(name),
            label: title,
            current,
            enabled: true,
            focus: &self.focus[slot],
            menu,
        };
        ui::pop_up(self.palette, button.at_most(self.most), move |_, cx| {
            settings.update(cx, |me, cx| me.toggle_picker(name, cx))
        })
    }

    /// One card: its rows have the room of Settings, and its menus and buttons share a width.
    fn rows<T>(&self, build: impl FnOnce() -> T) -> T {
        ui::roomy(|| ui::same_width(self.most, build))
    }

    fn picker_open(&self, name: &str, cx: &App) -> bool {
        self.settings.read(cx).picker == Some(name)
    }

    /// The menu of the picker `name`: the list `settings.<name>.list` and each option under
    /// `settings.<name>.option.<value>`. `choose` gets the value of the one picked.
    fn options(
        &self,
        name: &str,
        choices: Vec<Choice>,
        focus: &[FocusHandle],
        choose: impl Fn(&mut Settings, &str, &mut Context<Settings>) + 'static,
    ) -> ui::Menu {
        let choose = Rc::new(choose);
        let close = self.settings.clone();
        let menu = ui::Menu::new(settings_id(&format!("{name}.list")), move |cx| {
            close.update(cx, |me, cx| me.close_picker(cx))
        });
        choices
            .into_iter()
            .zip(focus)
            .fold(menu, |menu, ((value, label, selected), focus)| {
                let settings = self.settings.clone();
                let choose = Rc::clone(&choose);
                menu.option(
                    settings_id(&format!("{name}.option.{value}")),
                    label,
                    None,
                    selected,
                    focus,
                    move |_, cx| settings.update(cx, |me, cx| choose(me, &value, cx)),
                )
            })
    }
}

/// The hook id of a control of this view: `settings.<name>`.
fn settings_id(name: &str) -> SharedString {
    hook::id("settings", name)
}

/// A button that opens another place of Settings.
fn open_button(page: &Page, id: &str, label: &'static str, slot: usize, to: Place) -> AnyElement {
    let settings = page.settings.clone();
    ui::button(
        page.palette,
        settings_id(id),
        label,
        Kind::Plain,
        Some(&page.focus[slot]),
        true,
        move |_, cx| settings.update(cx, |me, cx| me.open_place(to, cx)),
    )
    .into_any_element()
}

/// The button of the notice `message` about a missing permission.
fn open_permissions(page: &Page, id: &str, message: &str) -> AnyElement {
    let to = Place::Page(SettingsPage::Permissions);
    let word = crate::shortcuts::panel::permissions_word(message);
    open_button(page, id, word, slots::PERMISSIONS, to)
}

fn open_devices(page: &Page, id: &str, slot: usize) -> AnyElement {
    open_button(page, id, "Open Devices", slot, Place::View(View::Devices))
}

/// Why the last change did not happen, with the way to Devices when only that helps.
fn notice_of(page: &Page, id: &str, message: String) -> AnyElement {
    let button = (message == super::ai::NO_AI_MODEL)
        .then(|| open_devices(page, "notice.devices", slots::NOTICE));
    ui::notice_row(
        page.palette,
        settings_id(id),
        message,
        Notice::Alert,
        button,
    )
}

/// The scope of the rows of reading aloud, in Settings and on Talk back.
const READING: &str = "settings.readAloud";

/// The rows of the Read aloud page, drawn by Read aloud itself so Talk back shows the
/// same voice. Preview carries the last error of a read.
fn read_aloud_rows(row: RowId, page: &Page, cx: &mut App) -> Vec<AnyElement> {
    const SCOPE: &str = READING;
    let Some(read) = page.settings.read(cx).read_aloud.clone() else {
        return Vec::new();
    };
    let palette = page.palette;
    match row {
        RowId::Voice => crate::read_aloud::panel::voice_rows(palette, &read, SCOPE, cx),
        RowId::Blend => crate::read_aloud::panel::blend_rows(palette, &read, SCOPE, cx),
        RowId::ReadSpeed => vec![crate::read_aloud::panel::speed_row(
            palette, &read, SCOPE, cx,
        )],
        _ => {
            let mut rows = vec![crate::read_aloud::panel::preview_row(
                palette, &read, SCOPE, cx,
            )];
            rows.extend(crate::read_aloud::panel::notice_rows(
                palette, &read, SCOPE, cx,
            ));
            rows
        }
    }
}

/// The lines a row draws: none when it does not apply, such as the endpoint fields while AI
/// cleanup runs on this computer.
fn rows_of(row: RowId, page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let on = |key: &str| page.settings.read(cx).stored_bool(key);
    let applies = match row {
        RowId::FlowBarIdle => on("overlay.enabled"),
        RowId::CueVolume => on("audio.cueSounds"),
        _ => true,
    };
    if !applies {
        return Vec::new();
    }
    match row {
        RowId::LaunchAtLogin => vec![general::launch_at_login(page, cx)],
        RowId::StartHidden => vec![general::start_hidden(page, cx)],
        RowId::WindowSize => vec![general::window_size(page, cx)],
        RowId::About => vec![general::about(page, cx)],
        RowId::HoldKey => shortcuts::slot(page, Slot::Hold, cx),
        RowId::HandsFree => shortcuts::slot(page, Slot::HandsFree, cx),
        RowId::PasteLast => shortcuts::slot(page, Slot::PasteLast, cx),
        RowId::CommandMode => shortcuts::slot(page, Slot::Command, cx),
        RowId::ReadAloud => shortcuts::slot(page, Slot::ReadAloud, cx),
        RowId::CleanSelection => shortcuts::slot(page, Slot::CleanSelection, cx),
        RowId::Language => language(page, cx),
        RowId::Microphone => microphone(page, cx),
        RowId::Voice | RowId::ReadSpeed | RowId::ReadPreview | RowId::Blend => {
            read_aloud_rows(row, page, cx)
        }
        RowId::Agents => vec![page.toggle(
            crate::agents_page::ENABLED,
            "Agents",
            "Allow agents to use Hushpen's capabilities for tasks",
            on(crate::agents_page::ENABLED),
            slots::AGENTS,
            Settings::toggle_agents,
        )],
        RowId::InputGain => vec![audio::input_gain(page, cx)],
        RowId::Enhance => vec![audio::enhance(page, cx)],
        RowId::MuteOutput => vec![audio::mute_output(page, cx)],
        RowId::Sounds => vec![audio::sounds(page, cx)],
        RowId::CueVolume => vec![audio::cue_volume(page, cx)],
        RowId::MaxLength => vec![audio::max_length(page, cx)],
        RowId::Rules => vec![cleanup::rules(page, cx)],
        RowId::SpokenPunctuation => vec![cleanup::spoken_punctuation(page, cx)],
        RowId::AiCleanup => vec![cleanup::ai_cleanup(page, cx)],
        RowId::AiSource => vec![cleanup::ai_source(page, cx)],
        RowId::AiWhere => vec![cleanup::ai_where(page, cx)],
        RowId::AiModel => cleanup::ai_model(page, cx),
        RowId::EndpointPreset => endpoint::preset(page, cx),
        RowId::EndpointUrl => endpoint::url(page, cx),
        RowId::EndpointModel => endpoint::model(page, cx),
        RowId::EndpointKey => endpoint::key(page, cx),
        RowId::EndpointTest => endpoint::test(page, cx),
        RowId::Profile => cleanup::profiles(page, cx),
        RowId::KeepLoaded => vec![engine::load_before_speak(page, cx)],
        RowId::IdlePolicy => vec![engine::idle_policy(page, cx)],
        RowId::IdleMinutes => engine::idle_minutes(page, cx),
        RowId::Gpu => vec![engine::gpu(page, cx)],
        RowId::Threads => vec![engine::threads(page, cx)],
        RowId::ShowFlowBar => vec![flow_bar::show(page, cx)],
        RowId::FlowBarIdle => vec![flow_bar::idle(page, cx)],
        RowId::FlowBarPosition => vec![screen::screen(page, cx)],
        RowId::DataFolder => vec![storage::data_folder(page, cx)],
        RowId::Retention => vec![storage::retention(page, cx)],
        RowId::VoiceNotes => vec![notes::detect(page, cx)],
        RowId::Meetings => vec![notes::meetings(page, cx)],
        RowId::MeetingsIgnored => vec![notes::ignored(page, cx)],
        RowId::UpdateCheck => vec![updates::check(page, cx)],
        RowId::AutoInstall => vec![updates::auto_install(page, cx)],
        RowId::UpdateStatus => updates::status(page, cx),
        RowId::ShareUsage => vec![updates::share_usage(page, cx)],
        // The first is the list of Models itself, the second a button in the toolbar, and the
        // third a button in the list of the profiles.
        RowId::SpeechModel | RowId::ResetShortcuts | RowId::Prompt => Vec::new(),
    }
}

fn language(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let Some(dictation) = &page.dictation else {
        return Vec::new();
    };
    let settings = page.settings.clone();
    let parts = crate::dictation::panel::language_setting(
        dictation,
        page.most,
        move |cx| settings.update(cx, |_, cx| cx.emit(View::Models)),
        cx,
    );
    let id = hook::id("home", "language.row");
    let mut rows = vec![page.labeled(id, "Language", &parts.detail, parts.button)];
    rows.extend(parts.notice);
    rows
}

fn microphone(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let mic = page.settings.read(cx).mic.clone();
    let denied = mic
        .read(cx)
        .notice()
        .is_some_and(|notice| notice.code == hushpen_core::error::MIC_PERMISSION);
    let button =
        denied.then(|| open_permissions(page, "mic.permissions", crate::mic::NEEDS_PERMISSION));
    let parts = crate::mic::panel::parts(&mic, page.most, button, cx);
    let id = settings_id("audio.mic");
    let mut rows = vec![page.labeled(id, "Microphone", parts.detail, parts.controls)];
    rows.extend(parts.more);
    rows
}

/// The lines of `row` on the page it lives on. The first one says where it is while a search hit
/// waits for it, and has a tint for a moment after that.
fn lines_of(row: RowId, page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let mut lines = rows_of(row, page, cx);
    let (reveal, tint) = {
        let me = page.settings.read(cx);
        let flashed = me.flash.is_some_and(|(at, _)| at == row);
        (
            me.reveal == Some(row),
            if flashed { me.flash_at } else { 0.0 },
        )
    };
    if lines.is_empty() || !(reveal || tint > 0.0) {
        return lines;
    }
    let first = lines.remove(0);
    let line = if reveal {
        placed(&page.settings, first)
    } else {
        div().relative().w_full().child(first)
    };
    lines.insert(
        0,
        line.children(flash(page.palette, tint)).into_any_element(),
    );
    lines
}

/// The blue that shows the row a search hit opened.
fn flash(palette: Palette, tint: f32) -> Option<impl IntoElement> {
    (tint > 0.0).then(|| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(size::ROW_PADDING - space::SM))
            .right(px(size::ROW_PADDING - space::SM))
            .rounded(px(radius::SELECTION))
            .bg(theme::faded(palette.accent, 0.1 * tint))
    })
}

/// `line`, which reports where it was laid out so the pane can scroll to it.
fn placed(settings: &Entity<Settings>, line: impl IntoElement) -> gpui_kit::Div {
    let settings = settings.clone();
    div().relative().w_full().child(line).child(
        gpui_kit::canvas(
            move |bounds, window, cx| {
                settings.update(cx, |me, _| me.reveal_at(bounds));
                window.refresh();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// The rows of `section` that show at once, and the ones folded under them.
fn split_rows(section: Section, page: &Page, cx: &mut App) -> (Vec<AnyElement>, Vec<AnyElement>) {
    let (mut rows, mut folded) = (Vec::new(), Vec::new());
    for meta in ROWS.iter().filter(|meta| meta.section == section) {
        if !meta.here() {
            continue;
        }
        let lines = lines_of(meta.id, page, cx);
        if meta.id.folded() {
            folded.extend(lines);
        } else {
            rows.extend(lines);
        }
    }
    (rows, folded)
}

/// The rows few people change, under one row that opens them. A page has one fold at most.
fn fold(section: Section, page: &Page, rows: Vec<AnyElement>, cx: &App) -> Option<AnyElement> {
    let label = if section == Section::Voice {
        "Mix voices"
    } else {
        "GPU and threads"
    };
    let (key, settings) = (section.place().key(), page.settings.clone());
    (!rows.is_empty()).then(|| {
        ui::fold(
            page.palette,
            settings_id(&format!("{key}.more")),
            label,
            page.settings.read(cx).storage.advanced_open(key),
            &page.focus[slots::FOLD],
            rows,
            move |cx| settings.update(cx, |me, cx| me.toggle_fold(key, cx)),
        )
    })
}

/// The card of `section`, or nothing where none of its rows applies.
fn card(section: Section, page: &Page, cx: &mut App) -> Option<AnyElement> {
    page.rows(|| section_card(section, page, cx))
}

fn section_card(section: Section, page: &Page, cx: &mut App) -> Option<AnyElement> {
    let (mut rows, folded) = split_rows(section, page, cx);
    rows.extend(fold(section, page, folded, cx));
    if rows.is_empty() {
        return None;
    }
    let help = match section {
        Section::Dictate => {
            let shortcuts = page.shortcuts.as_ref();
            let off = shortcuts.is_some_and(|shortcuts| shortcuts.read(cx).any_off());
            Some(if off {
                "Turn a shortcut on to change its keys.".to_owned()
            } else {
                "Click a shortcut, then press the keys. Esc cancels.".to_owned()
            })
        }
        Section::Bar => Some("Or drag the bar. It stays until you pick again.".to_owned()),
        Section::Profile => cleanup::profile_help(page, cx),
        Section::Voice => Some("All voice models run on this computer.".to_owned()),
        _ => None,
    };
    if section == Section::Dictate {
        // Why no key works comes before the keys.
        rows.splice(0..0, shortcuts::keys_off(page, cx));
    }
    if section == Section::Bar {
        rows = under_the_picture(rows);
    }
    Some(ui::card(
        settings_id(section.key()),
        page.palette,
        section.title(),
        rows,
        help,
    ))
}

/// The picture of the screen and the switch under it as one row, with no line between them.
fn under_the_picture(mut rows: Vec<AnyElement>) -> Vec<AnyElement> {
    if rows.len() < 2 {
        return rows;
    }
    // The switch leads the rows of the card, and the picture stands over it.
    let (switch, picture) = (rows.remove(0), rows.remove(0));
    let both = div()
        .flex()
        .flex_col()
        .w_full()
        .flex_none()
        .child(picture)
        .child(switch);
    rows.insert(0, both.into_any_element());
    rows
}

/// The cards that exist, each with its place in the one column of a narrow page.
fn put<const N: usize>(
    cards: [Option<AnyElement>; N],
    order: [usize; N],
) -> Vec<(usize, AnyElement)> {
    order
        .into_iter()
        .zip(cards)
        .filter_map(|(order, card)| card.map(|card| (order, card)))
        .collect()
}

/// The cards of one page other than General.
fn cards(
    at: SettingsPage,
    around: &Around,
    page: &Page,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (left, right) = match at {
        SettingsPage::General => (Vec::new(), Vec::new()),
        SettingsPage::Shortcuts => (
            put([card(Section::Dictate, page, cx)], [1]),
            put([card(Section::SelectedText, page, cx)], [2]),
        ),
        SettingsPage::Sound => (
            put([card(Section::Microphone, page, cx)], [1]),
            put([card(Section::Sounds, page, cx)], [2]),
        ),
        SettingsPage::Dictation => {
            let try_it = around.dictation.map(|dictation| {
                page.rows(|| crate::dictation::panel::try_it(dictation, around.shell, cx))
            });
            (
                put([try_it, card(Section::Speech, page, cx)], [1, 3]),
                put([card(Section::Bar, page, cx)], [2]),
            )
        }
        SettingsPage::Cleanup => (
            put(
                [
                    card(Section::Text, page, cx),
                    card(Section::AiCleanup, page, cx),
                ],
                [1, 2],
            ),
            put(
                [
                    card(Section::Profile, page, cx),
                    Some(example::example(page, window, cx)),
                ],
                [3, 4],
            ),
        ),
        SettingsPage::ReadAloud => (
            put([card(Section::Voice, page, cx)], [1]),
            put([read_aloud_key(page, cx)], [2]),
        ),
        SettingsPage::Calls => (
            put([card(Section::Calls, page, cx)], [1]),
            put([card(Section::YourData, page, cx)], [2]),
        ),
        SettingsPage::Permissions => {
            // One card with long texts and up to two buttons in a row, so it is as wide as the page.
            let card = page.rows(|| permissions(page, cx));
            return ui::columns(false, put([card], [1]), Vec::new());
        }
        SettingsPage::App => (
            put(
                [
                    card(Section::Start, page, cx),
                    card(Section::Window, page, cx),
                ],
                [1, 3],
            ),
            put(
                [
                    card(Section::Updates, page, cx),
                    card(Section::About, page, cx),
                ],
                [2, 4],
            ),
        ),
    };
    if left.is_empty() {
        // Such as Calls on a system that cannot notice one.
        return ui::columns(page.wide, right, left);
    }
    ui::columns(page.wide, left, right)
}

/// The shortcut of Read aloud, which is also with the other shortcuts.
fn read_aloud_key(page: &Page, cx: &mut App) -> Option<AnyElement> {
    let rows = page.rows(|| rows_of(RowId::ReadAloud, page, cx));
    let id = settings_id("readAloud.shortcut");
    (!rows.is_empty()).then(|| ui::card(id, page.palette, "Shortcut", rows, None))
}

/// What the system lets Hushpen do, under the name of the system.
fn permissions(page: &Page, cx: &mut App) -> Option<AnyElement> {
    let permissions = page.settings.read(cx).permissions.clone()?;
    let palette = page.palette;
    let mut rows =
        crate::onboarding::panel::permissions::rows(palette, &permissions, "settings", cx);
    if rows.is_empty() {
        return None;
    }
    if let Some(notice) = permissions.read(cx).notice().map(str::to_owned) {
        let id = settings_id("permissions.notice");
        rows.push(ui::notice_row(palette, id, notice, Notice::Info, None));
    }
    let system = match Os::current() {
        Os::Mac => "macOS",
        Os::Windows => "Windows",
        _ => "Linux",
    };
    let id = settings_id("permissions");
    Some(ui::card(id, palette, system, rows, None))
}

/// General: the path, the settings people change most under the problem each solves, and the way
/// to all others. The rows are the ones of their own pages, so a change here is the same there.
fn general(page: &Page, cx: &mut App) -> AnyElement {
    let short = Page {
        look: Look::Short,
        ..page.copy()
    };
    let rows = |ids: &[RowId], cx: &mut App| -> Vec<AnyElement> {
        ids.iter()
            .filter(|id| ROWS.iter().any(|meta| meta.id == **id && meta.here()))
            .flat_map(|id| rows_of(*id, &short, cx))
            .collect()
    };
    let problem = |key: &str, title: &'static str, rows: Vec<AnyElement>| {
        let id = settings_id(&format!("general.{key}"));
        (!rows.is_empty()).then(|| ui::card(id, page.palette, title, rows, None))
    };
    let hear = page.rows(|| rows(&[RowId::Microphone, RowId::InputGain, RowId::Enhance], cx));
    let words = page.rows(|| {
        let mut words = rows(&[RowId::Language], cx);
        words.extend(quick::speech_model(&short, cx));
        words.extend(rows(&[RowId::AiCleanup], cx));
        words.push(cleanup::profile_menu(&short, cx));
        words
    });
    let key = page.rows(|| rows(&[RowId::HoldKey], cx));
    let way = page.rows(|| {
        let mut way = vec![flow_bar::place(&short, cx)];
        way.extend(rows(&[RowId::Sounds, RowId::MuteOutput], cx));
        let calls = |meta: &search::RowMeta| meta.id == RowId::Meetings && meta.here();
        if ROWS.iter().any(calls) {
            // What happens to a recording is part of the choice, so this row keeps its help.
            way.push(notes::meetings(page, cx));
        }
        way.extend(rows(&[RowId::LaunchAtLogin], cx));
        way
    });
    let slow = page.rows(|| rows(&[RowId::KeepLoaded, RowId::Gpu, RowId::Threads], cx));
    let problems = ui::columns(
        page.wide,
        put(
            [
                problem("hear", "It does not hear me", hear),
                problem("words", "It writes the wrong words", words),
                problem("key", "I want another key", key),
            ],
            [1, 2, 4],
        ),
        put(
            [
                problem("way", "It is in my way", way),
                problem("slow", "It is slow", slow),
            ],
            [3, 5],
        ),
    );
    let searching = !page.settings.read(cx).query.trim().is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(size::CARD_GAP))
        .w_full()
        .child(path::path(page, cx))
        .child(problems)
        .child(all_other(page, cx))
        .child(if searching {
            hits(&page.settings, cx)
        } else {
            places(page, cx)
        })
        .into_any_element()
}

impl Page {
    fn copy(&self) -> Self {
        Self {
            palette: self.palette,
            settings: self.settings.clone(),
            shortcuts: self.shortcuts.clone(),
            dictation: self.dictation.clone(),
            focus: self.focus.clone(),
            options: self.options.clone(),
            ..*self
        }
    }
}

/// The words All other settings with the search field of General at their right.
fn all_other(page: &Page, cx: &App) -> AnyElement {
    const TITLE: &str = "All other settings";
    let line = div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .pt(px(space::XS))
        .child(
            div()
                .id(settings_id("list.heading"))
                .test_support()
                .role(Role::Heading)
                .aria_label(TITLE)
                .pl(px(space::XS))
                .text_token(TOOLBAR_TITLE)
                .text_color(page.palette.label)
                .child(TITLE),
        )
        .children(field(&page.settings, size::FIELD_WIDTH, cx).map(|field| {
            let settings = page.settings.clone();
            // Enter and Esc work here as they do in the toolbar.
            div()
                .on_key_down(move |event, window, cx| {
                    let taken = settings.update(cx, |me, cx| match event.keystroke.key.as_str() {
                        "enter" => me.open_first_hit(window, cx),
                        "escape" => me.clear_search(window, cx),
                        _ => false,
                    });
                    if taken {
                        cx.stop_propagation();
                    }
                })
                .child(field)
        }));
    if page.settings.read(cx).reveal_field {
        placed(&page.settings, line).into_any_element()
    } else {
        line.into_any_element()
    }
}

/// The two cards of places General leads to: the name of each over the names of what is there.
fn places(page: &Page, cx: &mut App) -> AnyElement {
    let palette = page.palette;
    let mut focus = page.focus[slots::LIST..].iter();
    let mut columns = Vec::new();
    for (index, list) in Place::LISTS.into_iter().enumerate() {
        let rows = list
            .into_iter()
            .zip(focus.by_ref())
            .map(|(place, focus)| {
                let holds = place.holds();
                let settings = page.settings.clone();
                ListRow {
                    id: settings_id(&format!("list.{}", place.key())),
                    label: format!("{}: {holds}", place.title()).into(),
                    focus: focus.clone(),
                    picked: None,
                    content: div()
                        .flex()
                        .items_center()
                        .gap(px(space::MD))
                        .w_full()
                        .min_w_0()
                        .py(px(space::SM))
                        .child(
                            ui::text_column()
                                .child(ui::title(palette).child(place.title()))
                                .child(ui::secondary(palette).truncate().child(holds)),
                        )
                        .child(ui::glyph(palette, IconName::ChevronRight))
                        .into_any_element(),
                    press: Box::new(move |_, cx| {
                        settings.update(cx, |me, cx| me.open_place(place, cx))
                    }),
                }
            })
            .collect();
        let mut card =
            ui::group_frame(settings_id(&format!("list.{index}")), palette).py(px(space::XS));
        if index == 1 {
            // The page of Agents is in the sidebar, so the list has its switch.
            // The room makes it as high as the rows under it.
            for line in lines_of(RowId::Agents, page, cx) {
                let row = div()
                    .id(settings_id("list.agents"))
                    .test_support()
                    .py(px(space::XXS))
                    .child(line);
                card = card.child(row).child(ui::line(palette));
            }
        }
        let card = card.child(ui::list(palette, rows));
        columns.push((index, card.into_any_element()));
    }
    let right = columns.split_off(1);
    ui::columns(page.wide, columns, right)
}

/// What the search found: the name of each row and of the place it is in. A click opens that
/// place with the row in view.
pub(crate) fn hits(settings: &Entity<Settings>, cx: &mut App) -> AnyElement {
    let palette = theme::palette(cx);
    let me = settings.read(cx);
    let row = |key: String, label: SharedString, place: &'static str| {
        (
            settings_id(&format!("hit.{key}")),
            SharedString::from(format!("{label}, {place}")),
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .w_full()
                .min_w_0()
                .child(ui::title(palette).flex_1().min_w_0().child(label))
                .child(
                    div()
                        .flex_none()
                        .text_token(SECONDARY)
                        .text_color(palette.label_secondary)
                        .child(place),
                )
                .child(ui::glyph(palette, IconName::ChevronRight))
                .into_any_element(),
        )
    };
    type Press = Box<dyn Fn(&mut Window, &mut App)>;
    let mut found: Vec<((SharedString, SharedString, AnyElement), Press)> = Vec::new();
    for id in search::visible(&me.query) {
        let Some(meta) = ROWS.iter().find(|meta| meta.id == id) else {
            continue;
        };
        let settings = settings.clone();
        found.push((
            row(meta.key.to_owned(), meta.label.into(), id.place().title()),
            Box::new(move |window, cx| settings.update(cx, |me, cx| me.open_hit(id, window, cx))),
        ));
    }
    for (key, title) in me.permission_hits(cx) {
        let settings = settings.clone();
        let to = SettingsPage::Permissions;
        found.push((
            row(format!("permissions.{key}"), title.into(), to.title()),
            Box::new(move |window, cx| {
                settings.update(cx, |me, cx| {
                    me.search_for("", window, cx);
                    me.open_place(Place::Page(to), cx);
                })
            }),
        ));
    }
    let rows: Vec<ListRow> = found
        .into_iter()
        .zip(&me.hit_focus)
        .map(|(((id, label, content), press), focus)| ListRow {
            id,
            label,
            focus: focus.clone(),
            picked: None,
            content,
            press,
        })
        .collect();
    let frame = ui::group_frame(settings_id("hits"), palette).py(px(space::XS));
    if rows.is_empty() {
        return frame
            .child(ui::notice_row(
                palette,
                settings_id("search.empty"),
                "No settings match. Try another word, such as \"microphone\".".to_owned(),
                Notice::Info,
                None,
            ))
            .into_any_element();
    }
    frame.child(ui::list(palette, rows)).into_any_element()
}

/// The rows of Settings that show under the list of a view of its own: the memory of the models
/// on Models, and where AI cleanup runs on Devices.
pub(crate) fn model_controls(
    settings: &Entity<Settings>,
    view: View,
    memory_already_visible: bool,
    cx: &mut App,
) -> Option<AnyElement> {
    let page = Page::new(settings, None, None, cx);
    page.rows(|| model_rows(&page, view, memory_already_visible, cx))
}

fn model_rows(
    page: &Page,
    view: View,
    memory_already_visible: bool,
    cx: &mut App,
) -> Option<AnyElement> {
    let palette = page.palette;
    let section = if view == View::Models {
        Section::Models
    } else {
        Section::Devices
    };
    // The cleanup model shows on the Cleanup page and among the models.
    let mut rows = if view == View::Models {
        rows_of(RowId::AiModel, page, cx)
    } else {
        Vec::new()
    };
    let mut folded = Vec::new();
    for meta in ROWS.iter().filter(|meta| meta.section == section) {
        let memory = matches!(
            meta.id,
            RowId::KeepLoaded | RowId::IdlePolicy | RowId::IdleMinutes
        );
        if !meta.here() || (memory && memory_already_visible) {
            continue;
        }
        let lines = lines_of(meta.id, page, cx);
        if meta.id.folded() {
            folded.extend(lines);
        } else {
            rows.extend(lines);
        }
    }
    rows.extend(fold(section, page, folded, cx));
    if rows.is_empty() {
        return None;
    }
    if let Some(message) = page.settings.read(cx).notice.clone() {
        let id = "source.notice";
        // On Devices itself there is no page to open.
        rows.push(if view == View::Devices {
            ui::notice_row(palette, settings_id(id), message, Notice::Alert, None)
        } else {
            notice_of(page, id, message)
        });
    }
    let help = (view == View::Models).then(|| {
        (
            settings_id("models.help"),
            "GPU and thread changes reload the speech model.".to_owned(),
        )
    });
    Some(ui::titled_section(
        palette,
        settings_id("source.heading"),
        section.title(),
        ui::group(settings_id("source.group"), palette, rows),
        help,
    ))
}

/// The page Settings is on, or what the search found. General keeps its cards during a search and
/// lists the hits under its own field.
pub(crate) fn render(
    settings: &Entity<Settings>,
    around: &Around,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut page = Page::new(settings, around.shortcuts, around.dictation, cx);
    page.wide = around.wide;
    page.most = around.wide.then_some(COLUMN_POP_UP);
    let (at, searching, notice) = {
        let me = settings.read(cx);
        (me.page, !me.query.trim().is_empty(), me.notice.clone())
    };
    let notice = notice.map(|message| {
        ui::group(
            settings_id("notice.group"),
            page.palette,
            vec![notice_of(&page, "notice", message)],
        )
    });
    let body = match at {
        SettingsPage::General => general(&page, cx),
        _ if searching => hits(settings, cx),
        _ => cards(at, around, &page, window, cx),
    };
    div()
        .id(settings_id("list"))
        .flex()
        .flex_col()
        .gap(px(size::CARD_GAP))
        .w_full()
        .children(notice)
        .child(body)
        .into_any_element()
}

/// The search field for the right end of the toolbar, or nothing before it is attached.
pub fn search_field(settings: &Entity<Settings>, cx: &App) -> Option<impl IntoElement + use<>> {
    field(settings, size::SEARCH_FIELD_WIDTH, cx)
}

fn field(settings: &Entity<Settings>, width: f32, cx: &App) -> Option<impl IntoElement + use<>> {
    let palette = theme::palette(cx);
    let state = settings.read(cx).search.clone()?;
    Some(div().w(px(width)).flex_none().child(ui::search_field(
        palette,
        settings_id("search"),
        "Search settings",
        &state,
    )))
}
