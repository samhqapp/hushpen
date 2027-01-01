//! The Models view: its title row, its notices, and the order of its cards, which
//! [`super::table`] draws. The model step of onboarding shows the speech models in compact rows
//! ([`speech_rows`]), and a row's details button opens its sheet ([`super::sheet`]).

use super::remote::{Phase, THIS_COMPUTER_NAME};
use super::{DELETE, INFO, ModelState, Models, PRIMARY, Row, SET_DEFAULT, table};
use crate::hook;
use crate::theme::{self, BODY, Palette, SECONDARY, StyledType, size, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Background, Bounds, Context, Entity, FocusHandle, Font, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, TextAlign, TextRun, Window, canvas, div, fill, font,
    linear_color_stop, linear_gradient, point, px,
};
use hushpen_core::catalog::{Languages, ModelKind};
use hushpen_core::remote::THIS_COMPUTER;

/// The hook id of a part of an onboarding row, `onboarding.model.<part>.<index>`, with the index
/// of [`Models::all_rows`].
fn id_of(part: &str, index: usize) -> SharedString {
    hook::indexed("onboarding", &format!("model.{part}"), index)
}

/// What one row shows, read out of [`Models`] before the elements are built.
pub(super) struct RowView {
    pub index: usize,
    pub name: String,
    pub detail: String,
    pub bytes: u64,
    /// A newly added model (`"new"` in the catalog).
    pub new: bool,
    pub state: ModelState,
    pub updating: bool,
    /// The speech model a dictation uses.
    pub default: bool,
    /// Accuracy and speed in half dots, 1 to 10, of a speech or cleanup model with details.
    pub meters: Option<(u8, u8)>,
    focus: [FocusHandle; 4],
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

pub fn render(
    models: &Entity<Models>,
    settings: Option<&Entity<crate::settings::Settings>>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let palette = theme::palette(cx);
    let (sections, notice, query, clear_focus, any_rows, server) = {
        let models = models.read(cx);
        let mut sections: Vec<_> = ModelKind::ALL
            .into_iter()
            .map(|kind| (kind, table::lines(models, kind)))
            .collect();
        sections.retain(|(_, lines)| !lines.is_empty());
        (
            sections,
            models
                .notice()
                .map(|notice| (notice.message.clone(), notice.retry.is_some())),
            models.query().trim().to_owned(),
            models.search.clear.clone(),
            !models.all_rows().is_empty(),
            models
                .remote()
                .map(|remote| (remote.name.clone(), remote.phase.clone())),
        )
    };

    let mut page = div()
        .flex()
        .flex_col()
        .gap(px(size::CARD_GAP))
        .w_full()
        .pb(px(space::MD));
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
    if query.is_empty() && any_rows {
        page = page.child(table::in_use_cards(palette, models.read(cx)));
    }
    for (kind, lines) in sections {
        page = page.child(
            div()
                // While a server reads its list, the list it had last time shows dimmed.
                .opacity(if dimmed { 0.45 } else { 1.0 })
                .child(table::section(palette, models, kind, lines, cx)),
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
    let buttons = ui::same_width(None, || {
        div()
            .flex_none()
            .flex()
            .gap(px(space::SM))
            .children(retry.then(|| button("notice.retry", "Try Again", Models::retry_download)))
            .child(button("notice.dismiss", "Dismiss", Models::dismiss_notice))
    });
    buttons.into_any_element()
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

/// The speech rows as the model step of onboarding shows them, with a progress bar in place of
/// the description while a model downloads.
pub fn speech_rows(palette: Palette, models: &Entity<Models>, cx: &App) -> Vec<AnyElement> {
    let views: Vec<RowView> = {
        let models = models.read(cx);
        let default = models.effective();
        let (start, rows) = models.of_kind(ModelKind::Speech);
        rows.iter()
            .enumerate()
            .filter(|(_, row)| models.listed(row))
            .map(|(offset, row)| local_view(start + offset, row, &default, models.local_bytes(row)))
            .collect()
    };
    views
        .into_iter()
        .map(|view| model_row(palette, models, view))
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
pub(super) fn row_view(index: usize, row: &Row, default: &str, models: &Models) -> RowView {
    let mut view = local_view(index, row, default, models.display_bytes(row));
    if let Some((state, _)) = models.remote_state(row) {
        view.state = state;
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
    if models.waits_for_its_model(row) {
        view.detail = models.what_it_waits_for();
    }
    view
}

fn local_view(index: usize, row: &Row, default: &str, bytes: u64) -> RowView {
    let detail = match (&row.entry.info, row.state) {
        (_, ModelState::Failed) => super::failure_text(&row.entry),
        (Some(info), _) => info.description.clone(),
        (None, _) => languages_text(row.entry.languages),
    };
    let speech = row.entry.kind == ModelKind::Speech;
    let rated = speech || row.entry.kind == ModelKind::Cleanup;
    RowView {
        index,
        name: row.entry.name.clone(),
        detail,
        bytes,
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
    }
}

/// The two slots after Details: the middle one, then the last one. Each action has one slot, so
/// a download, a delete or a new default never moves a button, and the last slot (Download,
/// Cancel or Delete) lines up in every row. A failed row offers Download again and Delete.
fn actions(view: &RowView) -> [Option<Action>; 2] {
    match view.state {
        ModelState::NotDownloaded => [None, Some(Action::Download)],
        ModelState::Downloading { .. } => [None, Some(Action::Cancel)],
        ModelState::Verifying => [None, None],
        ModelState::Ready if !view.default => [Some(Action::SetDefault), Some(Action::Delete)],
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
fn badge(palette: Palette, badge: Badge, index: usize) -> AnyElement {
    let (part, word) = match badge {
        Badge::Default => ("default", "Default"),
        Badge::New => ("new", "New"),
    };
    etched_badge(palette, id_of(part, index), word)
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
        let trial = theme::trial::color_or;
        if dark {
            Self {
                light: trial("etch_light", 0x363636FF),
                shadow: trial("etch_shadow", 0x161616FF),
                plate: (
                    trial("etch_top", 0x2E2E2EFF),
                    trial("etch_bottom", 0x383838FF),
                ),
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

/// The name, its badge, and the state word over the description; then, lightest to heaviest, the
/// meters, the size, and the icon buttons. Every column has a fixed width and the buttons have
/// fixed slots, so no state change moves a column, in this row or any other.
fn model_row(palette: Palette, models: &Entity<Models>, view: RowView) -> AnyElement {
    let index = view.index;
    // The default has its badge in place of a word.
    let word = state_word(palette, view.state, false, view.updating);
    let name_line = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(
            ui::title(palette)
                .id(id_of("name", index))
                .test_support()
                .child(view.name.clone()),
        )
        .children(badge_of(&view).map(|kind| badge(palette, kind, index)))
        .children(word.map(|(text, tone)| {
            div()
                .id(id_of("state", index))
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
    let under = if downloading {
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
                    .id(id_of("progress", index))
                    .test_support()
                    .role(Role::ProgressIndicator)
                    .aria_label("Download progress"),
            )
            .into_any_element()
    } else {
        ui::secondary(palette)
            .id(id_of("detail", index))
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
                .map(|(accuracy, speed)| meters(palette, index, accuracy, speed)),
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
                        .id(id_of("size", index))
                        .test_support()
                        .w(px(size::MODEL_SIZE_WIDTH))
                        .text_right()
                        .child(format_size(view.bytes)),
                )
                .child(icon_buttons(palette, models, &view)),
        );

    ui::row(palette)
        .gap(px(space::MD))
        .id(id_of("row", index))
        .test_support()
        .child(ui::text_column().child(name_line).child(under))
        .child(controls)
        .into_any_element()
}

/// The height of one line of `token` text.
fn line_height(token: theme::TextToken) -> f32 {
    token.size * token.line_height
}

/// The accuracy over the speed, each with its name.
fn meters(palette: Palette, index: usize, accuracy: u8, speed: u8) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .w(px(size::MODEL_METER_WIDTH))
        .child(meter(
            palette,
            id_of("accuracy", index),
            ("Accuracy", ACCURACY),
            accuracy,
            palette.accent_mark,
            (true, line_height(BODY)),
        ))
        .child(meter(
            palette,
            id_of("speed", index),
            ("Speed", SPEED),
            speed,
            palette.label_secondary,
            (true, line_height(SECONDARY)),
        ))
        .into_any_element()
}

/// One meter: its label, then five dots with `halves` half dots filled in `fill`. Its name and
/// tooltip say it in words, such as `Accuracy: High (4.5 of 5)`.
pub(super) fn meter(
    palette: Palette,
    id: SharedString,
    (label, words): (&'static str, [&'static str; 5]),
    halves: u8,
    fill: Rgba,
    (show_label, height): (bool, f32),
) -> impl IntoElement + use<> {
    let text = format!("{label}: {}", scale(halves, words));
    // Much dimmer than a filled gray Speed dot, so 3 of 5 never reads as 5 in Dark.
    let empty = palette.dot_empty;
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
fn icon_buttons(palette: Palette, models: &Entity<Models>, view: &RowView) -> AnyElement {
    let index = view.index;
    let details = {
        let models = models.clone();
        ui::quiet_icon_button(
            palette,
            id_of("info", index),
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
                Some(action) => button(palette, models, view, action),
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

fn button(palette: Palette, models: &Entity<Models>, view: &RowView, action: Action) -> AnyElement {
    let index = view.index;
    let press = {
        let models = models.clone();
        move |_: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| {
                let Some(id) = models.all_rows().get(index).map(|row| row.entry.id.clone()) else {
                    return;
                };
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
        id_of(action.element(), index),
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
        ModelKind::Speech | ModelKind::SpeechExtra => &["speech to text", "speech recognition"],
        ModelKind::Cleanup => &["text cleanup"],
        ModelKind::Voice => &["text to speech", "voices"],
        ModelKind::VoiceExtra => &["neutts add-ons", "text to speech", "voices"],
        ModelKind::Speakers => &["speaker labels", "meetings"],
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCURACY, SPEED, format_size, scale};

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
