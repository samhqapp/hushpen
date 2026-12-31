//! The Models view: a section for each kind of model (speech to text, text cleanup, text to
//! speech), with a row for each model. A row's details button opens its sheet
//! ([`super::sheet`]). The model step of onboarding draws the speech rows with the same builder
//! ([`speech_rows`]).

use super::remote::{Phase, THIS_COMPUTER_NAME};
use super::{DELETE, INFO, ModelState, Models, PRIMARY, Row, SET_DEFAULT, search};
use crate::hook;
use crate::theme::{self, BODY, Palette, SECONDARY, StyledType, size, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Background, Bounds, Context, Entity, FocusHandle, Font, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, TextAlign, TextRun, Window, canvas, div, fill, font,
    linear_color_stop, linear_gradient, point, px, svg,
};
use hushpen_core::catalog::{Languages, ModelKind};
use hushpen_core::remote::THIS_COMPUTER;

/// Where a row is drawn. Its hook ids are `models.<part>.<index>` in the Models view and
/// `onboarding.model.<part>.<index>` on the model step, with the index of
/// [`Models::all_rows`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Models,
    Onboarding,
}

impl Place {
    fn id(self, part: &str, index: usize) -> SharedString {
        match self {
            Place::Models => hook::indexed("models", part, index),
            Place::Onboarding => hook::indexed("onboarding", &format!("model.{part}"), index),
        }
    }
}

/// What one row shows, read out of [`Models`] before the elements are built.
struct RowView {
    index: usize,
    kind: ModelKind,
    name: String,
    detail: String,
    bytes: u64,
    /// A newly added model (`"new"` in the catalog).
    new: bool,
    state: ModelState,
    updating: bool,
    /// The speech model a dictation uses.
    default: bool,
    /// Accuracy and speed in half dots, 1 to 10, of a speech or cleanup model with details.
    meters: Option<(u8, u8)>,
    focus: [FocusHandle; 4],
    /// What a paired server is doing with the model, such as "Downloading", in place of the
    /// state word.
    busy: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Download,
    Cancel,
    SetDefault,
    Delete,
}

impl Action {
    fn icon(self) -> IconName {
        match self {
            Action::Download => IconName::Download,
            Action::Cancel => IconName::X,
            Action::SetDefault => IconName::Star,
            Action::Delete => IconName::Trash,
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Action::Download => "Download",
            Action::Cancel => "Cancel",
            Action::SetDefault => "Set as default",
            Action::Delete => "Delete",
        }
    }

    /// The name in the accessibility tree, which says what the button does to which model.
    fn label(self, view: &RowView) -> String {
        let name = &view.name;
        match self {
            Action::Download => format!("Download {name}"),
            Action::Cancel if view.updating => format!("Cancel the update of {name}"),
            Action::Cancel => format!("Cancel the download of {name}"),
            Action::SetDefault => format!("Set {name} as default"),
            Action::Delete => format!("Delete {name}"),
        }
    }

    fn element(self) -> &'static str {
        match self {
            Action::Download => "download",
            Action::Cancel => "cancel",
            Action::SetDefault => "select",
            Action::Delete => "delete",
        }
    }

    /// The slot of the button after Details, which is also its focus handle in [`Row::focus`].
    fn slot(self) -> usize {
        match self {
            Action::Download | Action::Cancel => PRIMARY,
            Action::SetDefault => SET_DEFAULT,
            Action::Delete => DELETE,
        }
    }
}

/// The heading and the help line of each section.
fn section_text(kind: ModelKind) -> (&'static str, &'static str) {
    match kind {
        ModelKind::Speech => (
            "Speech to Text",
            "Turns your speech into text. Each model says which languages it supports and if it can translate.",
        ),
        ModelKind::Cleanup => (
            "Text cleanup",
            "Fixes grammar and punctuation when AI cleanup is on.",
        ),
        ModelKind::Voice => ("Text to Speech", "Reads text and files aloud."),
        ModelKind::VoiceExtra => (
            "NeuTTS add-ons",
            "Optional parts of NeuTTS. To make a voice from a recording, download the voice encoder.",
        ),
        ModelKind::Speakers => ("Speaker labels", "Tells who said what in a meeting."),
    }
}

pub fn render(
    models: &Entity<Models>,
    settings: Option<&Entity<crate::settings::Settings>>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let palette = theme::palette(cx);
    let mut extra_packs = Vec::new();
    let (sections, notice, query, clear_focus, any_rows, server) = {
        let models = models.read(cx);
        let remote = models.remote();
        let default = models
            .remote_default()
            .unwrap_or_else(|| models.effective());
        let cleanup = remote.is_none().then(|| models.active_cleanup()).flatten();
        let query = models.query().to_owned();
        // Every row stays in its kind's section, the models on the device first. Both halves
        // keep the order of the library, so only a finished download or a delete moves a row.
        let mut sections: Vec<(ModelKind, Vec<RowView>)> = ModelKind::ALL
            .into_iter()
            .map(|kind| (kind, Vec::new()))
            .collect();
        for (index, row) in models.all_rows().iter().enumerate() {
            // A server holds speech and cleanup models, never voices.
            if (remote.is_some() && models.remote_state(row).is_none())
                || !search::matches(row, &query)
            {
                continue;
            }
            if query.trim().is_empty() && !models.listed(row) {
                extra_packs.push(index);
                continue;
            }
            let mut view = row_view(index, row, &default, models);
            view.default |= cleanup.as_deref() == Some(row.entry.id.as_str());
            if let Some((_, views)) = sections.iter_mut().find(|(kind, _)| *kind == view.kind) {
                views.push(view);
            }
        }
        sections.retain(|(kind, views)| {
            !views.is_empty() || (*kind == ModelKind::Speech && !extra_packs.is_empty())
        });
        for (_, views) in &mut sections {
            installed_first(views, |view| (view.state, view.updating));
        }
        (
            sections,
            models
                .notice()
                .map(|notice| (notice.message.clone(), notice.retry.is_some())),
            query,
            models.search.clear.clone(),
            !models.all_rows().is_empty(),
            remote.map(|remote| (remote.name.clone(), remote.phase.clone())),
        )
    };

    let mut page = div().flex().flex_col().gap(px(space::XXXL)).w_full();
    let dimmed = matches!(&server, Some((_, Phase::Loading)));
    if let Some((name, phase)) = &server {
        page = page.children(server_notice(palette, models, name, phase));
    }
    if let Some((message, retry)) = notice {
        page = page.child(ui::group(
            hook::id("models", "notices"),
            palette,
            vec![ui::notice_row(
                palette,
                hook::id("models", "notice"),
                message,
                Notice::Alert,
                Some(notice_buttons(palette, models, retry)),
            )],
        ));
    }
    if sections.is_empty() && any_rows && !query.is_empty() {
        page = page.child(no_match(palette, models, &query, clear_focus.as_ref()));
    }
    for (kind, views) in sections {
        let (title, help) = section_text(kind);
        let key = kind.key();
        let after_pack = views
            .iter()
            .rposition(|view| models.read(cx).all_rows()[view.index].entry.is_tinyasr())
            .map_or(views.len(), |index| index + 1);
        let mut rows: Vec<_> = views
            .into_iter()
            .map(|view| model_row(palette, models, view, Place::Models))
            .collect();
        if kind == ModelKind::Speech && !extra_packs.is_empty() {
            let mut packs = vec![pack_toggle(palette, models, &extra_packs, cx)];
            if models.read(cx).search.show_packs {
                let data = models.read(cx);
                let default = data.remote_default().unwrap_or_else(|| data.effective());
                packs.extend(extra_packs.iter().map(|&index| {
                    let view = row_view(index, &data.all_rows()[index], &default, data);
                    crate::motion::joining(
                        hook::indexed("models", "joining", index),
                        model_row(palette, models, view, Place::Models),
                    )
                }));
            }
            rows.splice(after_pack..after_pack, packs);
        }
        page = page.child(
            div()
                // While a server reads its list, the list it had last time shows dimmed.
                .opacity(if dimmed { 0.45 } else { 1.0 })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .gap(px(space::XS + space::XXS))
                        .child(model_heading(palette, kind, title))
                        .child(ui::section(
                            palette,
                            ui::group(hook::id("models", &format!("list.{key}")), palette, rows),
                            Some((hook::id("models", &format!("help.{key}")), help.to_owned())),
                        )),
                ),
        );
    }
    // The models come first; how long they stay loaded is set once, so it sits below them.
    if query.is_empty() {
        page = page.child(super::in_use::Disclosure(palette, models.clone()));
    }
    if query.is_empty()
        && server.is_none()
        && let Some(settings) = settings
    {
        page = page.children(crate::settings::model_controls(
            settings,
            crate::views::View::Models,
            models.read(cx).shows_local_memory_controls(),
            cx,
        ));
    }
    page
}

fn pack_toggle(
    palette: Palette,
    models: &Entity<Models>,
    indices: &[usize],
    cx: &App,
) -> AnyElement {
    let data = models.read(cx);
    let expanded = data.search.show_packs;
    let focus = data.search.packs.clone();
    let target = models.clone();
    let sizes = indices.iter().map(|&i| data.all_rows()[i].entry.bytes());
    let low = format_size(sizes.clone().min().unwrap_or_default());
    let high = format_size(sizes.max().unwrap_or_default());
    let detail = match indices.len() {
        1 => format!("1 pack, {low}"),
        n if low == high => format!("{n} packs, {low} each"),
        n => format!("{n} packs, {low} to {high} each"),
    };
    let title = if expanded {
        "Fewer TinyASR languages"
    } else {
        "More TinyASR languages"
    };
    crate::motion::moving(
        "models.packs.motion",
        f32::from(expanded),
        crate::motion::BASE,
        move |at| {
            let id = hook::id("models", "packs");
            let mut row = ui::row(palette)
                .relative()
                .child(ui::hover_fill(&id, palette.hover(), 0.0))
                .gap(px(space::MD))
                .pr(px(size::ROW_PADDING + 5.0))
                .id(id)
                .test_support()
                .role(Role::Button)
                .aria_label(format!("{title}, {detail}"))
                .aria_expanded(expanded)
                .cursor_pointer()
                .active(move |style| style.bg(palette.hover()))
                .focus_visible(move |style| style.bg(palette.hover()));
            if let Some(focus) = &focus {
                row = row.track_focus(focus);
            }
            row.child(provider_icon(palette, "TinyASR "))
                .child(title)
                .child(ui::secondary(palette).flex_1().child(detail))
                .child(
                    svg()
                        .path(IconName::ChevronRight.path())
                        .size(px(12.0))
                        .text_color(palette.label_secondary)
                        .with_transformation(gpui_kit::Transformation::rotate(gpui_kit::radians(
                            at * std::f32::consts::FRAC_PI_2,
                        ))),
                )
                .on_click(move |_, _, cx| {
                    target.update(cx, |models, cx| {
                        models.search.show_packs = !models.search.show_packs;
                        cx.notify();
                    })
                })
        },
    )
    .into_any_element()
}

/// Whether the device has the model's files. An update keeps the earlier files until it ends,
/// and a damaged file is still there to delete.
fn installed(state: ModelState, updating: bool) -> bool {
    match state {
        ModelState::Ready | ModelState::Verifying | ModelState::Failed => true,
        ModelState::Downloading { .. } => updating,
        ModelState::NotDownloaded => false,
    }
}

/// Moves the installed models to the front. The sort is stable, so each half keeps its order.
fn installed_first<T>(rows: &mut [T], state: impl Fn(&T) -> (ModelState, bool)) {
    rows.sort_by_key(|row| {
        let (state, updating) = state(row);
        !installed(state, updating)
    });
}

/// The pop-up before the search that picks whose models the list shows: This Mac, a paired
/// server with its reading, then Add Device….
fn device_picker(palette: Palette, models: &Entity<Models>, cx: &App) -> AnyElement {
    let state = models.read(cx);
    let choices = state.device_choices();
    let current = state.remote().map(|remote| remote.id.clone());
    let current = current.as_deref().unwrap_or(THIS_COMPUTER);
    let focus = &state.picker_focus;
    let menu = state.device_menu_open().then(|| {
        let close = {
            let models = models.clone();
            move |cx: &mut App| models.update(cx, |models, cx| models.close_device_menu(cx))
        };
        let count = choices.len();
        let menu = choices.iter().enumerate().fold(
            ui::Menu::new(hook::id("models", "device.list"), close),
            |menu, (slot, choice)| {
                let (models, id) = (models.clone(), choice.id.clone());
                let menu = menu.option(
                    hook::id("models", &format!("device.{}", choice.id)),
                    choice.name.clone(),
                    Some(choice.detail.clone()),
                    choice.id == current,
                    &focus[slot + 1],
                    move |_, cx| models.update(cx, |models, cx| models.pick_device(&id, cx)),
                );
                let menu = menu.tone(if choice.ready && choice.id != THIS_COMPUTER {
                    palette.success
                } else {
                    palette.label_secondary
                });
                if slot + 1 == count {
                    menu.separator()
                } else {
                    menu
                }
            },
        );
        let models = models.clone();
        menu.option(
            hook::id("models", "device.add"),
            "Add Device\u{2026}",
            None,
            false,
            &focus[count + 1],
            move |_, cx| models.update(cx, |models, cx| models.add_device(cx)),
        )
    });
    let name = choices
        .iter()
        .find(|choice| choice.id == current)
        .map_or_else(
            || THIS_COMPUTER_NAME.to_owned(),
            |choice| choice.name.clone(),
        );
    let toggle = {
        let models = models.clone();
        move |_: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| models.toggle_device_menu(cx))
        }
    };
    ui::pop_up(
        palette,
        ui::PopUp {
            id: hook::id("models", "device"),
            label: "Device",
            current: name,
            enabled: true,
            focus: &focus[0],
            menu,
        },
        toggle,
    )
}

/// The buttons of the view's notice: Try Again for a failed download, and Dismiss.
fn notice_buttons(palette: Palette, models: &Entity<Models>, retry: bool) -> AnyElement {
    let button = |key: &str, label: &'static str, press: fn(&mut Models, &mut Context<Models>)| {
        let models = models.clone();
        ui::button(
            palette,
            hook::id("models", key),
            label,
            Kind::Plain,
            None,
            true,
            move |_, cx| models.update(cx, press),
        )
    };
    div()
        .flex_none()
        .flex()
        .gap(px(space::SM))
        .children(retry.then(|| button("notice.retry", "Try Again", Models::retry_download)))
        .child(button("notice.dismiss", "Dismiss", Models::dismiss_notice))
        .into_any_element()
}

/// The row over the list of a server: it reads the list, or it did not answer, with Try Again.
fn server_notice(
    palette: Palette,
    models: &Entity<Models>,
    name: &str,
    phase: &Phase,
) -> Option<AnyElement> {
    let (text, kind, retry) = match phase {
        Phase::Loaded => return None,
        Phase::Loading => (
            format!("Reading the model list on {name}\u{2026}"),
            Notice::Info,
            None,
        ),
        Phase::Failed(_) => {
            let models = models.clone();
            (
                format!(
                    "{name} did not answer. It may be in sleep mode or switched off. The list shows the models {name} had when it last answered."
                ),
                Notice::Failure,
                Some(
                    ui::button(
                        palette,
                        hook::id("models", "device.retry"),
                        "Try Again",
                        Kind::Plain,
                        None,
                        true,
                        move |_, cx| models.update(cx, |models, cx| models.read_list(cx)),
                    )
                    .into_any_element(),
                ),
            )
        }
    };
    Some(
        ui::group(
            hook::id("models", "device.notices"),
            palette,
            vec![ui::notice_row(
                palette,
                hook::id("models", "device.notice"),
                text,
                kind,
                retry,
            )],
        )
        .into_any_element(),
    )
}

/// The speech rows as the model step of onboarding shows them: the rows of the Models view,
/// with a progress bar in place of the description while a model downloads.
pub fn speech_rows(palette: Palette, models: &Entity<Models>, cx: &App) -> Vec<AnyElement> {
    let views: Vec<RowView> = {
        let models = models.read(cx);
        let default = models.effective();
        let (start, rows) = models.of_kind(ModelKind::Speech);
        rows.iter()
            .enumerate()
            .filter(|(_, row)| models.listed(row))
            .map(|(offset, row)| local_view(start + offset, row, &default))
            .collect()
    };
    views
        .into_iter()
        .map(|view| model_row(palette, models, view, Place::Onboarding))
        .collect()
}

/// The group that says no model matches, with a button that clears the search.
fn no_match(
    palette: Palette,
    models: &Entity<Models>,
    query: &str,
    focus: Option<&FocusHandle>,
) -> AnyElement {
    let models = models.clone();
    let clear = ui::button(
        palette,
        hook::id("models", "search.clear"),
        "Clear",
        Kind::Plain,
        focus,
        true,
        move |window, cx| {
            models.update(cx, |models, cx| models.clear_search(window, cx));
        },
    );
    ui::group(
        hook::id("models", "search.empty.group"),
        palette,
        vec![ui::notice_row(
            palette,
            hook::id("models", "search.empty"),
            format!("No models match \"{query}\""),
            Notice::Info,
            Some(clear.into_any_element()),
        )],
    )
    .into_any_element()
}

/// The right end of the title row: the search field, then Benchmarks, which opens the page with
/// the numbers behind the dots. Nothing before the field is attached.
pub fn search_field(models: &Entity<Models>, cx: &App) -> Option<impl IntoElement + use<>> {
    let palette = theme::palette(cx);
    let (state, focus) = {
        let models = models.read(cx);
        (
            models.search_field_state()?.clone(),
            models.search.benchmarks.clone(),
        )
    };
    let open = {
        let models = models.clone();
        move |_: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| models.open_benchmarks(cx));
        }
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(device_picker(palette, models, cx))
            .child(
                div()
                    .w(px(size::SEARCH_FIELD_WIDTH))
                    .flex_none()
                    .child(ui::search_field(
                        palette,
                        hook::id("models", "search"),
                        "Search models",
                        &state,
                    )),
            )
            .child(ui::button(
                palette,
                hook::id("models", "benchmarks"),
                "Benchmarks",
                Kind::Plain,
                focus.as_ref(),
                true,
                open,
            )),
    )
}

/// The row as `models` shows it: on this computer, or on the picked server.
fn row_view(index: usize, row: &Row, default: &str, models: &Models) -> RowView {
    let mut view = local_view(index, row, default);
    if let Some((state, busy)) = models.remote_state(row) {
        view.state = state;
        view.busy = busy;
        view.updating = false;
        if state != ModelState::Failed {
            view.detail = match &row.entry.info {
                Some(info) => info.description.clone(),
                None => languages_text(row.entry.languages),
            };
        }
    }
    if view.state != ModelState::Failed
        && let Some(info) = &row.entry.info
        && !info.recommended_for.is_empty()
    {
        view.detail.clone_from(&info.recommended_for);
    }
    view
}

fn local_view(index: usize, row: &Row, default: &str) -> RowView {
    let detail = match (&row.entry.info, row.state) {
        (_, ModelState::Failed) => super::failure_text(&row.entry),
        (Some(info), _) => info.description.clone(),
        (None, _) => languages_text(row.entry.languages),
    };
    let speech = row.entry.kind == ModelKind::Speech;
    let rated = speech || row.entry.kind == ModelKind::Cleanup;
    RowView {
        index,
        kind: row.entry.kind,
        name: row.entry.name.clone(),
        detail,
        bytes: row.entry.bytes(),
        new: row.entry.new,
        state: row.state,
        updating: row.updating,
        default: speech && row.entry.id == default,
        meters: row
            .entry
            .info
            .as_ref()
            .filter(|_| rated)
            .map(|info| (info.accuracy, info.speed)),
        focus: row.focus.clone(),
        busy: None,
    }
}

/// The two slots after Details: the middle one, then the last one. Each action has one slot, so
/// a download, a delete or a new default never moves a button, and the last slot (Download,
/// Cancel or Delete) lines up in every row. Only a speech model can be made the default here;
/// Settings chooses the cleanup model, and Read aloud the voice. A failed row offers Download
/// again and Delete.
fn actions(view: &RowView) -> [Option<Action>; 2] {
    let speech = view.kind == ModelKind::Speech;
    match view.state {
        ModelState::NotDownloaded => [None, Some(Action::Download)],
        ModelState::Downloading { .. } => [None, Some(Action::Cancel)],
        ModelState::Verifying => [None, None],
        ModelState::Ready if speech && !view.default => {
            [Some(Action::SetDefault), Some(Action::Delete)]
        }
        ModelState::Ready => [None, Some(Action::Delete)],
        ModelState::Failed => [Some(Action::Download), Some(Action::Delete)],
    }
}

/// Details and the two action slots: every row reserves all three, in every state.
const SLOTS: usize = 3;

/// The one badge a row shows, in this priority (D-40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Badge {
    /// The speech model a dictation uses, or the cleanup model AI cleanup uses.
    Default,
    /// `"new"` in the catalog.
    New,
}

fn badge_of(view: &RowView) -> Option<Badge> {
    if view.default {
        Some(Badge::Default)
    } else {
        view.new.then_some(Badge::New)
    }
}

/// The etched label (owner, 2026-12-10): a sunken gray plate with pressed-in gray text, the
/// classic Mac OS look. No accent color.
fn badge(palette: Palette, badge: Badge, place: Place, index: usize) -> AnyElement {
    let (part, word) = match badge {
        Badge::Default => ("default", "Default"),
        Badge::New => ("new", "New"),
    };
    etched_badge(palette, place.id(part, index), word)
}

/// The etched plate with `word`, also the grade of a voice in the voice picker.
pub(crate) fn etched_badge(palette: Palette, id: SharedString, word: &'static str) -> AnyElement {
    let dark = palette.appearance.is_dark();
    // The layout box takes the word's width with see-through text; the canvas paints the
    // plate and the text on whole device pixels.
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(word)
        .relative()
        .flex_none()
        .h(px(BADGE_HEIGHT))
        .px(px(6.0))
        .text_color(theme::rgba_of(0x00000000))
        .text_size(px(BADGE_TEXT))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(BADGE_HEIGHT))
        .whitespace_nowrap()
        .child(word)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    paint_badge(
                        bounds,
                        word,
                        Etch::of(dark, palette.label_secondary),
                        window,
                        cx,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

pub(super) const BADGE_HEIGHT: f32 = 15.0;
const BADGE_TEXT: f32 = 10.0;

/// The colors of the etched plate. The plate is opaque, made for the group fill it sits on, so
/// its 1 pt top shadow and bottom light never mix with what is under it.
#[derive(Clone, Copy)]
struct Etch {
    /// The 1 pt edge under the plate: light catching the lower lip.
    light: Rgba,
    /// The top edge: the plate's sunken shadow.
    shadow: Rgba,
    /// The plate, darker at the top than at the bottom.
    plate: (Rgba, Rgba),
    text: Rgba,
    /// The 1 pt copy of the text that makes it look pressed in: above it in Dark, below in Light.
    engrave: (Rgba, f32),
}

impl Etch {
    fn of(dark: bool, text: Rgba) -> Self {
        let rgba = theme::rgba_of;
        if dark {
            Self {
                light: rgba(0x363636FF),
                shadow: rgba(0x161616FF),
                plate: (rgba(0x2E2E2EFF), rgba(0x383838FF)),
                text,
                engrave: (rgba(0x000000B3), -1.0),
            }
        } else {
            Self {
                light: rgba(0xFFFFFFFF),
                shadow: rgba(0xC4C4C4FF),
                plate: (rgba(0xDBDBDBFF), rgba(0xE4E4E4FF)),
                text,
                engrave: (rgba(0xFFFFFFD9), 1.0),
            }
        }
    }
}

fn paint_badge(
    bounds: Bounds<Pixels>,
    word: &'static str,
    etch: Etch,
    window: &mut Window,
    cx: &mut App,
) {
    let font_size = px(BADGE_TEXT);
    let face = Font {
        weight: FontWeight::SEMIBOLD,
        ..font(theme::FONT_FAMILY)
    };
    let cap = f32::from(
        cx.text_system()
            .cap_height(cx.text_system().resolve_font(&face), font_size),
    );
    let shape = |color: Rgba, window: &mut Window| {
        let run = TextRun {
            len: word.len(),
            font: face.clone(),
            color: color.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(word.into(), font_size, &[run], None)
    };
    let line = shape(etch.text, window);
    let scale = window.scale_factor();
    let (top, line_top) = badge_place(
        f32::from(bounds.origin.y),
        cap,
        f32::from(line.ascent),
        f32::from(line.descent),
        scale,
    );
    let plate = |y: f32, height: f32| {
        Bounds::new(
            point(bounds.origin.x, px(y)),
            gpui_kit::size(bounds.size.width, px(height)),
        )
    };
    let radius = px(4.0);
    // The edges and the engraving are one point, as the mock-up the owner picked draws them.
    let pt = 1.0;
    window.paint_quad(fill(plate(top, BADGE_HEIGHT + pt), etch.light).corner_radii(radius));
    window.paint_quad(fill(plate(top, BADGE_HEIGHT), etch.shadow).corner_radii(radius));
    window.paint_quad(
        fill(
            plate(top + pt, BADGE_HEIGHT - pt),
            linear_gradient(
                180.0,
                linear_color_stop(etch.plate.0, 0.0),
                linear_color_stop(etch.plate.1, 1.0),
            ),
        )
        .corner_radii(radius),
    );
    let left = bounds.origin.x + (bounds.size.width - line.width) / 2.0;
    let (engrave, offset) = etch.engrave;
    for (line, y) in [
        (shape(engrave, window), line_top + offset * pt),
        (line, line_top),
    ] {
        let _ = line.paint(
            point(left, px(y)),
            px(BADGE_HEIGHT),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

/// Where a badge paints at `scale` device pixels per point, from the top its layout gave it:
/// the capsule top on a whole device pixel, and the top of the text line whose baseline lands
/// on a whole device pixel with the same space above the caps as below the baseline. Caps have
/// no descenders, so the cap height is centered, not the line box. gpui puts the baseline
/// `(line height - ascent - descent) / 2 + ascent` below the line top.
pub(super) fn badge_place(top: f32, cap: f32, ascent: f32, descent: f32, scale: f32) -> (f32, f32) {
    let snap = |value: f32| (value * scale).round() / scale;
    let top = snap(top);
    let baseline = top + BADGE_HEIGHT - snap((BADGE_HEIGHT - cap) / 2.0);
    (
        top,
        baseline - (BADGE_HEIGHT - ascent - descent) / 2.0 - ascent,
    )
}

/// The provider icon of a row in the Models view, and the space above and below its two lines.
const PROVIDER_ICON: f32 = 18.0;
const ROW_SPACE: f32 = space::XS + space::XXS;

/// The one-color icon of the company behind the model. The name beside it says the same, so it
/// has no label of its own.
fn provider_icon(palette: Palette, name: &str) -> impl IntoElement + use<> {
    svg()
        .path(crate::assets::model_icon(name))
        .opacity(0.8)
        .size(px(PROVIDER_ICON))
        .flex_none()
        .text_color(palette.label)
}

/// The provider's icon in the Models view; the name, its badge, and the state word over the
/// description; then, lightest to heaviest, the meters, the size, and the icon buttons. Every
/// column has a fixed width and the buttons have fixed slots, so no state change moves a
/// column, in this row or any other.
fn model_row(palette: Palette, models: &Entity<Models>, view: RowView, place: Place) -> AnyElement {
    let index = view.index;
    let word =
        match view.busy {
            Some(busy) => Some((busy.to_owned(), palette.label_secondary)),
            // The model of AI cleanup is "Used for cleanup", of read aloud "In use"; a speech
            // default has its badge instead.
            None => state_word(palette, view.state, view.default, view.updating).and_then(
                |(text, tone)| match view.kind {
                    ModelKind::Speech if text == "Default" => None,
                    ModelKind::Speech => Some((text, tone)),
                    ModelKind::Cleanup => Some((text.replace("Default", "Used for cleanup"), tone)),
                    _ => Some((text.replace("Default", "In use"), tone)),
                },
            ),
        };
    let name_line = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(
            ui::title(palette)
                .id(place.id("name", index))
                .test_support()
                .child(view.name.clone()),
        )
        .children(badge_of(&view).map(|kind| badge(palette, kind, place, index)))
        .children(word.map(|(text, tone)| {
            div()
                .id(place.id("state", index))
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .flex_none()
                .whitespace_nowrap()
                .text_token(SECONDARY)
                .text_color(tone)
                .child(text)
        }));
    let downloading = matches!(view.state, ModelState::Downloading { .. });
    let under = if place == Place::Onboarding && downloading {
        let fraction = view
            .state
            .percent()
            .map_or(0.0, |percent| percent as f32 / 100.0);
        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(line_height(SECONDARY)))
            .child(
                ui::track(palette, fraction)
                    .id(place.id("progress", index))
                    .test_support()
                    .role(Role::ProgressIndicator)
                    .aria_label("Download progress"),
            )
            .into_any_element()
    } else {
        ui::secondary(palette)
            .id(place.id("detail", index))
            .test_support()
            .w_full()
            .child(view.detail.clone())
            .into_any_element()
    };
    let controls = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .children(
            view.meters
                .map(|(accuracy, speed)| meters(palette, place, index, accuracy, speed)),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(space::SM))
                .w(px(size::MODEL_SIZE_WIDTH
                    + space::SM
                    + ui::icon_group_width(SLOTS, size::MODEL_ICON_GAP)))
                .child(
                    ui::value(palette)
                        .id(place.id("size", index))
                        .test_support()
                        .w(px(size::MODEL_SIZE_WIDTH))
                        .text_right()
                        .child(format_size(view.bytes)),
                )
                .child(icon_buttons(palette, models, place, &view)),
        );

    let mut row = ui::row(palette).gap(px(space::MD));
    // The model step of onboarding keeps its compact rows.
    if place == Place::Models {
        row = row
            .py(px(ROW_SPACE))
            .child(provider_icon(palette, &view.name));
    }
    row.id(place.id("row", index))
        .test_support()
        .child(ui::text_column().child(name_line).child(under))
        .child(controls)
        .into_any_element()
}

/// The height of one line of `token` text.
fn line_height(token: theme::TextToken) -> f32 {
    token.size * token.line_height
}

const DOTS_WIDTH: f32 = 5.0 * size::MODEL_DOT + 4.0 * size::MODEL_DOT_GAP;
const BETWEEN_METERS: f32 = size::MODEL_METER_WIDTH - 2.0 * DOTS_WIDTH;

fn model_heading(palette: Palette, kind: ModelKind, title: &'static str) -> impl IntoElement {
    let label = |text: &'static str| {
        div()
            .whitespace_nowrap()
            .text_token(SECONDARY)
            .text_color(palette.label_secondary)
            .child(text)
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .child(ui::heading(
            palette,
            hook::id("models", &format!("heading.{}", kind.key())),
            title,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .pr(px(size::ROW_PADDING
                    + space::SM
                    + ui::icon_group_width(SLOTS, size::MODEL_ICON_GAP)))
                .children(
                    matches!(kind, ModelKind::Speech | ModelKind::Cleanup).then(|| {
                        div()
                            .flex()
                            .gap(px(BETWEEN_METERS))
                            .child(label("Accuracy").w(px(DOTS_WIDTH)).text_center())
                            .child(label("Speed").w(px(DOTS_WIDTH)).text_center())
                    }),
                )
                .child(label("Size").w(px(size::MODEL_SIZE_WIDTH)).text_right()),
        )
}

/// Models shares one header across rows. Onboarding keeps the labels by each meter.
fn meters(palette: Palette, place: Place, index: usize, accuracy: u8, speed: u8) -> AnyElement {
    let stacked = place == Place::Onboarding;
    let pair = div()
        .flex_none()
        .flex()
        .items_center()
        .w(px(size::MODEL_METER_WIDTH));
    let pair = if stacked {
        pair.flex_col()
    } else {
        pair.gap(px(BETWEEN_METERS))
    };
    pair.child(meter(
        palette,
        place.id("accuracy", index),
        ("Accuracy", ACCURACY),
        accuracy,
        palette.accent,
        (stacked, line_height(BODY)),
    ))
    .child(meter(
        palette,
        place.id("speed", index),
        ("Speed", SPEED),
        speed,
        palette.label_secondary,
        (stacked, line_height(SECONDARY)),
    ))
    .into_any_element()
}

/// One meter: its label, then five dots with `halves` half dots filled in `fill`. Its name and
/// tooltip say it in words, such as `Accuracy: High (4.5 of 5)`.
fn meter(
    palette: Palette,
    id: SharedString,
    (label, words): (&'static str, [&'static str; 5]),
    halves: u8,
    fill: Rgba,
    (show_label, height): (bool, f32),
) -> impl IntoElement {
    let text = format!("{label}: {}", scale(halves, words));
    // Much dimmer than a filled gray Speed dot, so 3 of 5 never reads as 5 in Dark.
    let empty = palette.separator;
    let dots = (0..5u8).map(|dot| {
        let background: Background = match halves.saturating_sub(dot * 2) {
            0 => empty.into(),
            // Half a dot: a hard stop in the middle, filled on the left.
            1 => linear_gradient(
                90.0,
                linear_color_stop(fill, 0.5),
                linear_color_stop(empty, 0.501),
            ),
            _ => fill.into(),
        };
        div()
            .flex_none()
            .size(px(size::MODEL_DOT))
            .rounded_full()
            .bg(background)
    });
    let line = div()
        .id(id)
        .test_support()
        .role(Role::Meter)
        .aria_label(text.clone())
        .flex()
        .items_center()
        .gap(px(size::MODEL_METER_GAP))
        .h(px(height))
        .children(show_label.then(|| {
            div()
                .flex_none()
                .w(px(size::MODEL_METER_LABEL))
                .whitespace_nowrap()
                .text_token(SECONDARY)
                .text_color(palette.label_secondary)
                .child(label)
        }))
        .child(
            div()
                .flex_none()
                .flex()
                .gap(px(size::MODEL_DOT_GAP))
                .children(dots),
        );
    ui::tooltip(line, text)
}

/// Details, then the two action slots of [`actions`], in a group of fixed width.
fn icon_buttons(
    palette: Palette,
    models: &Entity<Models>,
    place: Place,
    view: &RowView,
) -> AnyElement {
    let index = view.index;
    let details = {
        let models = models.clone();
        ui::quiet_icon_button(
            palette,
            place.id("info", index),
            IconName::Info,
            format!("Details of {}", view.name),
            "Details",
            &view.focus[INFO],
            move |window: &mut Window, cx: &mut App| {
                models.update(cx, |models, cx| models.open_details(index, window, cx));
            },
        )
        .into_any_element()
    };
    ui::icon_group(SLOTS, size::MODEL_ICON_GAP)
        .child(details)
        .children(actions(view).into_iter().map(|action| {
            match action {
                Some(action) => button(palette, models, place, view, action),
                // An empty slot keeps its place, so the next button never moves.
                None => div()
                    .flex_none()
                    .size(px(size::BUTTON_HEIGHT))
                    .into_any_element(),
            }
        }))
        .into_any_element()
}

/// The word after the name of a row, with its color. A model that is downloaded, or not, has
/// none; only a failure takes a status color.
pub(super) fn state_word(
    palette: Palette,
    state: ModelState,
    default: bool,
    updating: bool,
) -> Option<(String, Rgba)> {
    match state {
        ModelState::NotDownloaded => None,
        ModelState::Downloading { .. } if updating => Some((
            state.percent().map_or_else(
                || "Updating".into(),
                |percent| format!("Updating {percent}%"),
            ),
            palette.label,
        )),
        ModelState::Downloading { .. } => Some((
            state
                .percent()
                .map_or_else(|| "Starting".into(), |percent| format!("{percent}%")),
            palette.label,
        )),
        ModelState::Verifying => Some(("Checking".to_owned(), palette.label_secondary)),
        ModelState::Ready if default => Some(("Default".to_owned(), palette.label_secondary)),
        ModelState::Ready => None,
        ModelState::Failed => Some(("File damaged".to_owned(), palette.error)),
    }
}

/// The state of a model in words for the Status fact of its details sheet.
pub(super) fn status_text(
    palette: Palette,
    state: ModelState,
    default: bool,
    updating: bool,
) -> String {
    state_word(palette, state, default, updating).map_or_else(
        || match state {
            ModelState::Ready => "Downloaded".to_owned(),
            _ => "Not downloaded".to_owned(),
        },
        |(word, _)| word,
    )
}

pub(super) fn languages_text(languages: Languages) -> String {
    match languages {
        Languages::TinyAsr(codes) => {
            let names: Vec<_> = codes
                .iter()
                .map(|code| hushpen_core::language::label(code))
                .collect();
            return names.join(", ");
        }
        Languages::Multilingual => "Multilingual",
        Languages::English => "English only",
        Languages::European => "25 European languages",
        Languages::Cohere => "14 languages",
        Languages::NeuTts => "9 languages",
        Languages::Japanese => "Japanese",
    }
    .to_owned()
}

/// The words for 1 to 5 on the speed and the accuracy scales.
pub(super) const SPEED: [&str; 5] = ["Slowest", "Slow", "Moderate", "Fast", "Fastest"];
pub(super) const ACCURACY: [&str; 5] = ["Basic", "Fair", "Good", "High", "Highest"];

/// `Fast (4 of 5)` or `High (4.5 of 5)` for a value in half dots. A half takes the word below.
pub(super) fn scale(halves: u8, words: [&str; 5]) -> String {
    let word = words
        .get(usize::from((halves / 2).saturating_sub(1)))
        .copied()
        .unwrap_or_default();
    let dots = if halves.is_multiple_of(2) {
        (halves / 2).to_string()
    } else {
        format!("{}.5", halves / 2)
    };
    format!("{word} ({dots} of 5)")
}

fn button(
    palette: Palette,
    models: &Entity<Models>,
    place: Place,
    view: &RowView,
    action: Action,
) -> AnyElement {
    let index = view.index;
    let press = {
        let models = models.clone();
        move |_: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| {
                let Some(id) = models.all_rows().get(index).map(|row| row.entry.id.clone()) else {
                    return;
                };
                // A refused action shows its reason in the notice row.
                let _ = match (action, models.remote().is_some()) {
                    (Action::Download, true) => models.remote_download(&id, cx),
                    (Action::SetDefault, true) => models.remote_select(&id, cx),
                    (Action::Delete, true) => models.remote_delete(&id, cx),
                    _ => Ok(()),
                };
                if models.remote().is_some() {
                    return;
                }
                let done = match action {
                    Action::Download => models.download(&id, cx),
                    Action::Cancel => models.cancel(&id, cx),
                    Action::SetDefault => models.select(&id, cx),
                    Action::Delete => models.delete(&id, cx),
                };
                // A refused download has set its own notice.
                if let Err(error) = done
                    && models.notice().is_none()
                {
                    models.set_notice("MODEL_ACTION_FAILED", error);
                    cx.notify();
                }
            });
        }
    };
    ui::icon_button(
        palette,
        place.id(action.element(), index),
        action.icon(),
        action.label(view),
        action.tooltip(),
        &view.focus[action.slot()],
        press,
    )
    .into_any_element()
}

/// Sizes in the units whisper.cpp uses on its model page: KB below 1 MB, MB below 1 GB, then
/// GB.
pub fn format_size(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    let value = bytes as f64;
    if value < MB {
        format!("{:.0} KB", value / 1_000.0)
    } else if value < 1_000.0 * MB {
        format!("{:.0} MB", value / MB)
    } else {
        format!("{:.1} GB", value / (1_000.0 * MB))
    }
}

/// The names of the section a row is listed in, for the search: its heading, and the name it
/// had before.
pub(super) fn section_names(kind: ModelKind) -> &'static [&'static str] {
    match kind {
        ModelKind::Speech => &["speech to text", "speech recognition"],
        ModelKind::Cleanup => &["text cleanup"],
        ModelKind::Voice => &["text to speech", "voices"],
        ModelKind::VoiceExtra => &["neutts add-ons", "text to speech", "voices"],
        ModelKind::Speakers => &["speaker labels", "meetings"],
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCURACY, ModelState, SPEED, format_size, installed_first, scale};

    #[test]
    fn installed_models_come_first_and_each_half_keeps_its_order() {
        let loading = ModelState::Downloading { done: 1, total: 4 };
        let mut rows = [
            ("absent a", ModelState::NotDownloaded, false),
            ("ready b", ModelState::Ready, false),
            ("downloading c", loading, false),
            ("updating d", loading, true),
            ("damaged e", ModelState::Failed, false),
            ("absent f", ModelState::NotDownloaded, false),
            ("checking g", ModelState::Verifying, false),
        ];
        let order = [
            "ready b",
            "updating d",
            "damaged e",
            "checking g",
            "absent a",
            "downloading c",
            "absent f",
        ];
        for _ in 0..2 {
            installed_first(&mut rows, |row| (row.1, row.2));
            assert_eq!(rows.map(|row| row.0), order);
        }
    }

    #[test]
    fn sizes_use_decimal_megabytes_then_gigabytes() {
        assert_eq!(format_size(77_704_715), "78 MB");
        assert_eq!(format_size(1_624_555_275), "1.6 GB");
        assert_eq!(format_size(999_000_000), "999 MB");
        assert_eq!(format_size(48_200), "48 KB");
    }

    #[test]
    fn a_scale_names_the_word_and_the_value_of_five() {
        assert_eq!(scale(8, ACCURACY), "High (4 of 5)");
        assert_eq!(scale(9, ACCURACY), "High (4.5 of 5)");
        assert_eq!(scale(1, SPEED), "Slowest (0.5 of 5)");
        assert_eq!(scale(2, SPEED), "Slowest (1 of 5)");
        assert_eq!(scale(10, SPEED), "Fastest (5 of 5)");
    }
}
