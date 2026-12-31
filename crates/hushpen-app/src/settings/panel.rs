//! The Settings view: the sections of the page the sidebar picked, each a heading above a group.
//! The search field in the toolbar shows the matching rows of every page instead. Every control
//! has a stable hook id: `settings.<section>.<name>`.

mod audio;
pub(super) mod cleanup;
mod endpoint;
mod engine;
mod flow_bar;
mod general;
mod notes;
mod quick;
mod shortcuts;
mod storage;
mod updates;

use super::search::{self, ROWS, RowId};
use super::{Section, Settings, SettingsPage, slots};
use crate::dictation::Dictation;
use crate::hook;
use crate::shortcuts::Shortcuts;
use crate::theme::{self, Palette, StyledType as _, size, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, div, px,
};
use gpui_kit::{StatefulInteractiveElement as _, TestSupportExt as _};
pub(crate) use quick::{attention, quick};
use std::rc::Rc;

/// What a row builder reads: the colors, the view, and the focus handles of its controls.
pub(super) struct Page {
    pub(super) palette: Palette,
    pub(super) settings: Entity<Settings>,
    shortcuts: Option<Entity<Shortcuts>>,
    dictation: Option<Entity<Dictation>>,
    focus: Vec<FocusHandle>,
    options: Vec<FocusHandle>,
    /// Set for the Quick settings card, whose rows have no help line: how wide a pop-up button
    /// may be there.
    card: Option<f32>,
}

/// A change a control makes to the view.
type Act = fn(&mut Settings, &mut Context<Settings>);

/// One option of a picker: the value it stores, its label, and whether it is the current one.
type Choice = (String, String, bool);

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
            card: None,
        }
    }

    /// The row `id`: a title with one line of help, or the short row of a card.
    fn labeled(
        &self,
        id: SharedString,
        title: &'static str,
        detail: &str,
        trailing: impl IntoElement,
    ) -> AnyElement {
        if self.card.is_some() {
            return ui::card_row(self.palette, id, title, trailing);
        }
        ui::labeled_row(self.palette, id, title, Some(detail.to_owned()), trailing)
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
        let settings = self.settings.clone();
        let id = settings_id(name);
        let button = ui::PopUp {
            id: id.clone(),
            label: title,
            current,
            enabled: true,
            focus: &self.focus[slot],
            menu,
        };
        self.labeled(
            format!("{id}.row").into(),
            title,
            detail,
            ui::pop_up(self.palette, button.at_most(self.card), move |_, cx| {
                settings.update(cx, |me, cx| me.toggle_picker(name, cx))
            }),
        )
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

/// The button of a notice about a missing permission.
fn open_permissions(page: &Page, id: &str) -> AnyElement {
    let settings = page.settings.clone();
    ui::button(
        page.palette,
        settings_id(id),
        "Open Permissions",
        Kind::Plain,
        Some(&page.focus[slots::PERMISSIONS]),
        true,
        move |window, cx| {
            settings.update(cx, |me, cx| {
                me.search_for("", window, cx);
                me.open_page(SettingsPage::Permissions, cx);
            })
        },
    )
    .into_any_element()
}

fn open_devices(page: &Page, id: &str, slot: usize) -> AnyElement {
    let settings = page.settings.clone();
    ui::button(
        page.palette,
        settings_id(id),
        "Open Devices",
        Kind::Plain,
        Some(&page.focus[slot]),
        true,
        move |_, cx| settings.update(cx, |_, cx| cx.emit(crate::views::View::Devices)),
    )
    .into_any_element()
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

/// The rows of the Read aloud page, drawn by Read aloud itself so the Manual view shows the
/// same voice. Preview carries the last error of a read.
fn read_aloud_rows(row: RowId, page: &Page, cx: &mut App) -> Vec<AnyElement> {
    const SCOPE: &str = "settings.readAloud";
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
        RowId::FlowBarIdle | RowId::FlowBarPosition => on("overlay.enabled"),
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
        RowId::HoldKey => shortcuts::slot(page, hushpen_core::shortcut::Slot::Hold, cx),
        RowId::HandsFree => shortcuts::slot(page, hushpen_core::shortcut::Slot::HandsFree, cx),
        RowId::PasteLast => shortcuts::slot(page, hushpen_core::shortcut::Slot::PasteLast, cx),
        RowId::CommandMode => shortcuts::slot(page, hushpen_core::shortcut::Slot::Command, cx),
        RowId::ReadAloud => shortcuts::slot(page, hushpen_core::shortcut::Slot::ReadAloud, cx),
        RowId::CleanSelection => {
            shortcuts::slot(page, hushpen_core::shortcut::Slot::CleanSelection, cx)
        }
        RowId::ResetShortcuts => shortcuts::reset(page, cx),
        RowId::Language => page.dictation.as_ref().map_or_else(Vec::new, |dictation| {
            let settings = page.settings.clone();
            crate::dictation::panel::language_setting(
                dictation,
                page.card,
                move |cx| settings.update(cx, |_, cx| cx.emit(crate::views::View::Models)),
                cx,
            )
        }),
        RowId::Microphone => {
            let mic = page.settings.read(cx).mic.clone();
            let denied = mic
                .read(cx)
                .notice()
                .is_some_and(|notice| notice.code == hushpen_core::error::MIC_PERMISSION);
            let button = denied.then(|| open_permissions(page, "mic.permissions"));
            crate::mic::panel::rows(&mic, button, cx)
        }
        RowId::Voice | RowId::ReadSpeed | RowId::ReadPreview | RowId::Blend => {
            read_aloud_rows(row, page, cx)
        }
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
        RowId::Profile => vec![cleanup::profile(page, cx)],
        RowId::Prompt => vec![cleanup::prompt(page, cx)],
        RowId::Gpu => vec![engine::gpu(page, cx)],
        RowId::Threads => vec![engine::threads(page, cx)],
        RowId::IdlePolicy => vec![
            engine::load_before_speak(page, cx),
            engine::idle_policy(page, cx),
        ],
        RowId::IdleMinutes => engine::idle_minutes(page, cx),
        RowId::ShowFlowBar => vec![flow_bar::show(page, cx)],
        RowId::FlowBarIdle => vec![flow_bar::idle(page, cx)],
        RowId::FlowBarPosition => vec![flow_bar::position(page, cx)],
        RowId::DataFolder => vec![storage::data_folder(page, cx)],
        RowId::Retention => vec![storage::retention(page, cx)],
        RowId::VoiceNotes => vec![notes::detect(page, cx)],
        RowId::Meetings => vec![notes::meetings(page, cx)],
        RowId::MeetingsIgnored => vec![notes::ignored(page, cx)],
        RowId::UpdateCheck => vec![updates::check(page, cx)],
        RowId::AutoInstall => vec![updates::auto_install(page, cx)],
        RowId::UpdateStatus => updates::status(page, cx),
        RowId::ShareUsage => vec![updates::share_usage(page, cx)],
    }
}

pub(crate) fn model_controls(
    settings: &Entity<Settings>,
    view: crate::views::View,
    memory_already_visible: bool,
    cx: &mut App,
) -> Option<AnyElement> {
    let page = Page::new(settings, None, None, cx);
    let palette = page.palette;
    let notice = settings.read(cx).notice.clone();
    let mut rows: Vec<_> = ROWS
        .iter()
        .filter(|meta| {
            // The cleanup model shows on the Cleanup page and among the models.
            meta.id.destination() == Some(view)
                || (view == crate::views::View::Models && meta.id == RowId::AiModel)
        })
        .filter(|meta| {
            !memory_already_visible || !matches!(meta.id, RowId::IdlePolicy | RowId::IdleMinutes)
        })
        .flat_map(|meta| rows_of(meta.id, &page, cx))
        .collect();
    if !rows.is_empty()
        && let Some(message) = notice
    {
        let id = "source.notice";
        // On Devices itself there is no page to open.
        rows.push(if view == crate::views::View::Devices {
            ui::notice_row(palette, settings_id(id), message, Notice::Alert, None)
        } else {
            notice_of(&page, id, message)
        });
    }
    let title = if view == crate::views::View::Models {
        "Models on this computer"
    } else {
        "AI cleanup"
    };
    (!rows.is_empty()).then(|| {
        ui::titled_section(
            palette,
            settings_id("source.heading"),
            title,
            ui::group(settings_id("source.group"), palette, rows),
            None,
        )
    })
}

pub fn render(
    settings: &Entity<Settings>,
    shortcuts: Option<&Entity<Shortcuts>>,
    dictation: Option<&Entity<Dictation>>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let page = Page::new(settings, shortcuts, dictation, cx);
    let palette = page.palette;
    let (query, notice) = {
        let me = settings.read(cx);
        (me.query.clone(), me.notice.clone())
    };
    let visible = search::visible(&query);
    // A search shows the matching rows of every page; with none, the page the sidebar picked.
    let searching = !query.trim().is_empty();
    let (shown_page, reveal) = {
        let me = settings.read(cx);
        (me.page, me.reveal)
    };
    let mut sections = Vec::new();
    if searching {
        for view in [crate::views::View::Models, crate::views::View::Devices] {
            if let Some(&row) = visible.iter().find(|row| row.destination() == Some(view)) {
                let settings = settings.clone();
                sections.push(page_link(
                    palette,
                    settings_id(&format!("{}.open", view.key())),
                    view.title(),
                    move |window, cx| settings.update(cx, |me, cx| me.open_hit(row, window, cx)),
                ));
            }
        }
    }
    // The rows few people change, folded at the bottom of the page. A search shows them in place.
    let mut advanced = Vec::new();
    for section in Section::ALL {
        if !searching && section.page() != shown_page {
            continue;
        }
        let mut rows = Vec::new();
        for meta in ROWS.iter().filter(|meta| meta.section == section) {
            let above_the_list = meta.id == RowId::Language && !searching;
            if visible.contains(&meta.id) && meta.id.destination().is_none() && !above_the_list {
                let rows = if meta.id.advanced() && !searching {
                    &mut advanced
                } else {
                    &mut rows
                };
                let mut lines = rows_of(meta.id, &page, cx);
                if reveal == Some(meta.id) && !lines.is_empty() {
                    let first = lines.remove(0);
                    lines.insert(0, revealed(settings, first));
                }
                rows.extend(lines);
            }
        }
        if section == Section::Shortcuts
            && !rows.is_empty()
            && let Some(notice) = shortcuts::keys_off(&page, cx)
        {
            rows.insert(0, notice);
        }
        if !rows.is_empty() {
            let link = searching.then(|| open_link(&page, section, &visible));
            // A page's own section needs no heading: the toolbar already names it.
            let titled = searching || section.title() != shown_page.title();
            let more_help = match &page.shortcuts {
                Some(shortcuts) if section == Section::Shortcuts => shortcuts.read(cx).off_help(),
                _ => "",
            };
            sections.push(section_of(
                palette,
                section,
                rows,
                titled,
                link.flatten(),
                more_help,
            ));
        }
    }
    if !advanced.is_empty() {
        let toggle = settings.clone();
        sections.push(ui::advanced(
            palette,
            settings_id("advanced.rows"),
            settings.read(cx).storage.advanced_open(shown_page.key()),
            &page.focus[slots::ADVANCED],
            advanced,
            move |cx| toggle.update(cx, |me, cx| me.toggle_advanced(cx)),
        ));
    }
    let permissions = settings
        .read(cx)
        .permissions
        .clone()
        .filter(|_| searching || shown_page == SettingsPage::Permissions);
    if let Some(permissions) = permissions {
        let mut rows = crate::onboarding::panel::permissions::rows(
            palette,
            &permissions,
            "settings",
            &query,
            cx,
        );
        if !rows.is_empty()
            && let Some(notice) = permissions.read(cx).notice().map(str::to_owned)
        {
            rows.push(ui::notice_row(
                palette,
                settings_id("permissions.notice"),
                notice,
                Notice::Info,
                None,
            ));
        }
        if !rows.is_empty() {
            let group = ui::group(settings_id("permissions"), palette, rows);
            // On its own page the toolbar names it; a search gives it a heading and a link.
            sections.push(if searching {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS + space::XXS))
                    .w_full()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(space::SM))
                            .child(ui::heading(
                                palette,
                                settings_id("permissions.heading"),
                                "Permissions",
                            ))
                            .child(page_link(
                                palette,
                                settings_id("permissions.open"),
                                SettingsPage::Permissions.title(),
                                {
                                    let settings = settings.clone();
                                    move |window, cx| {
                                        settings.update(cx, |me, cx| {
                                            me.search_for("", window, cx);
                                            me.open_page(SettingsPage::Permissions, cx);
                                        });
                                    }
                                },
                            )),
                    )
                    .child(ui::section(palette, group, None))
                    .into_any_element()
            } else {
                ui::section(palette, group, None).into_any_element()
            });
        }
    }
    let mut list = div()
        .id(settings_id("list"))
        .flex()
        .flex_col()
        .gap(px(space::XXXL))
        .w_full();
    if let Some(message) = notice {
        list = list.child(ui::group(
            settings_id("notice.group"),
            palette,
            vec![notice_of(&page, "notice", message)],
        ));
    }
    if searching && sections.is_empty() {
        list = list.child(no_match(&page, &query));
    }
    list.children(sections)
}

/// The heading, the group, and the help line of one section. In a search the heading carries a
/// link to the page the section lives on.
fn section_of(
    palette: Palette,
    section: Section,
    rows: Vec<AnyElement>,
    titled: bool,
    link: Option<AnyElement>,
    more_help: &str,
) -> AnyElement {
    let group = ui::group(settings_id(section.key()), palette, rows);
    let footer = section.footer().map(|text| {
        (
            settings_id(&format!("{}.help", section.key())),
            format!("{text}{more_help}"),
        )
    });
    if !titled {
        return ui::section(palette, group, footer).into_any_element();
    }
    let heading_id = settings_id(&format!("{}.heading", section.key()));
    let Some(link) = link else {
        return ui::titled_section(palette, heading_id, section.title(), group, footer);
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS + space::XXS))
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(ui::heading(palette, heading_id, section.title()))
                .child(link),
        )
        .child(ui::section(palette, group, footer))
        .into_any_element()
}

/// "Show in Audio" at the right of a search heading: opens the page and scrolls to the first row
/// of the section the search found.
fn open_link(page: &Page, section: Section, visible: &[RowId]) -> Option<AnyElement> {
    let row = ROWS
        .iter()
        .find(|meta| {
            meta.section == section && meta.id.destination().is_none() && visible.contains(&meta.id)
        })?
        .id;
    let settings = page.settings.clone();
    Some(page_link(
        page.palette,
        settings_id(&format!("{}.open", section.key())),
        section.page().title(),
        move |window, cx| settings.update(cx, |me, cx| me.open_hit(row, window, cx)),
    ))
}

/// "Show in <page>" with a chevron, at the right of a search heading.
fn page_link(
    palette: Palette,
    id: gpui_kit::SharedString,
    to: &'static str,
    open: impl Fn(&mut gpui_kit::Window, &mut App) + 'static,
) -> AnyElement {
    let text = format!("Show in {to}");
    div()
        .id(id)
        .test_support()
        .role(gpui_kit::Role::Link)
        .aria_label(text.clone())
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XXS))
        .px(px(size::ROW_PADDING))
        .cursor_pointer()
        .text_token(crate::theme::SECONDARY)
        .text_color(palette.label_secondary)
        .hover(move |style| style.text_color(palette.label))
        .child(text)
        .child(
            gpui_kit::svg()
                .path(IconName::ChevronRight.path())
                .size(px(size::NAV_ICON * 0.7))
                .text_color(palette.label_tertiary),
        )
        .on_click(move |_, window, cx| open(window, cx))
        .into_any_element()
}

/// The first line of the row a search hit opened, which reports where it was laid out so the
/// pane can scroll to it.
fn revealed(settings: &Entity<Settings>, line: AnyElement) -> AnyElement {
    let settings = settings.clone();
    div()
        .relative()
        .w_full()
        .child(line)
        .child(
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
        .into_any_element()
}

/// The group that says no row matches, with a button that clears the search.
fn no_match(page: &Page, query: &str) -> AnyElement {
    let settings = page.settings.clone();
    let clear = ui::button(
        page.palette,
        settings_id("search.clear"),
        "Clear",
        Kind::Plain,
        Some(&page.focus[slots::SEARCH_CLEAR]),
        true,
        move |window, cx| {
            settings.update(cx, |me, cx| me.clear_search(window, cx));
        },
    );
    ui::group(
        settings_id("search.empty.group"),
        page.palette,
        vec![ui::notice_row(
            page.palette,
            settings_id("search.empty"),
            format!("No settings match \"{query}\""),
            Notice::Info,
            Some(clear.into_any_element()),
        )],
    )
    .into_any_element()
}

/// The search field for the right end of the toolbar, or nothing before it is attached.
pub fn search_field(settings: &Entity<Settings>, cx: &App) -> Option<impl IntoElement + use<>> {
    let palette = theme::palette(cx);
    let state: Entity<InputState> = settings.read(cx).search.clone()?;
    Some(
        div().w(px(size::SEARCH_FIELD_WIDTH)).flex_none().child(
            ui::field(palette, settings_id("search"), "Search settings", &state)
                .prefix(ui::glyph(palette, IconName::Search)),
        ),
    )
}
