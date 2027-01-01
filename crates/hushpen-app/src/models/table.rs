//! The Models page below its title row: the two models in use on top, then a table for each kind
//! of model. A row shows the model, its meters, its size and one button, which is as wide in
//! every state. A press anywhere else on the row opens the details. The language packs of TinyASR
//! share one row, whose button opens [`super::packs`].

use super::order::{Column, HEADS, Keys, Sort, arrange};
use super::panel::{ACCURACY, RowView, SPEED, etched_badge, format_size, row_view, state_word};
use super::{INFO, ModelState, Models, PRIMARY, Row, search};
use crate::hook;
use crate::theme::{
    BODY, BUTTON, Palette, SECONDARY, StyledType, TOOLBAR_TITLE, radius, size, space,
};
use crate::ui;
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
    relative, svg,
};
use hushpen_core::catalog::ModelKind;

/// The one width of the button of a row, in every state. "Language packs" is the widest.
pub(super) const SLOT_WIDTH: f32 = 120.0;
const HEAD_HEIGHT: f32 = 32.0;
const ROW_HEIGHT: f32 = 60.0;
const TILE: f32 = 32.0;
const CARD_TILE: f32 = 40.0;
/// The columns of the meters and the size. They hold the name of the column and its arrow.
const ACCURACY_WIDTH: f32 = 76.0;
const SPEED_WIDTH: f32 = 60.0;
const SIZE_WIDTH: f32 = 60.0;

/// What the button of a row offers, or says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Offer {
    Get,
    /// The files on disk are an earlier version, and their update stopped.
    Update,
    /// The download failed, or the file is damaged.
    Retry,
    /// It downloads, or updates; a press stops it.
    Cancel {
        percent: Option<u64>,
        update: bool,
    },
    /// Nothing to press: the file is checked, or a paired server works on it.
    Busy(&'static str),
    Use,
    InUse,
    /// On disk, and chosen in another place: the voices, the add-ons and the speaker labels.
    Downloaded,
    /// The language packs of TinyASR.
    Packs,
}

impl Offer {
    pub(super) fn text(&self) -> String {
        match self {
            Offer::Get => "Get",
            Offer::Update => "Update",
            Offer::Retry => "Retry",
            Offer::Cancel {
                percent: Some(percent),
                ..
            } => return format!("{percent}%"),
            Offer::Cancel { percent: None, .. } => "Starting",
            Offer::Busy(word) => word,
            Offer::Use => "Use",
            Offer::InUse => "In use",
            Offer::Downloaded => "Downloaded",
            Offer::Packs => "Language packs",
        }
        .to_owned()
    }

    /// The name in the accessibility tree, which says what the button does to which model.
    fn label(&self, name: &str) -> String {
        match self {
            Offer::Get => format!("Get {name}"),
            Offer::Update => format!("Update {name}"),
            Offer::Retry => format!("Download {name} again"),
            Offer::Cancel { update: true, .. } => format!("Cancel the update of {name}"),
            Offer::Cancel { update: false, .. } => format!("Cancel the download of {name}"),
            Offer::Busy(word) => format!("{word} {name}"),
            Offer::Use => format!("Use {name}"),
            Offer::InUse => format!("{name} is in use"),
            Offer::Downloaded => format!("{name} is downloaded"),
            Offer::Packs => format!("Language packs of {name}"),
        }
    }

    fn icon(&self) -> Option<IconName> {
        match self {
            Offer::Get => Some(IconName::Download),
            Offer::Update | Offer::Retry => Some(IconName::RefreshCw),
            Offer::Cancel { .. } => Some(IconName::X),
            _ => None,
        }
    }

    /// The part of the hook id, such as `models.download.3`.
    fn part(&self) -> &'static str {
        match self {
            Offer::Get | Offer::Update | Offer::Retry => "download",
            Offer::Cancel { .. } => "cancel",
            Offer::Busy(_) => "busy",
            Offer::Use => "select",
            Offer::InUse => "current",
            Offer::Downloaded => "downloaded",
            Offer::Packs => "packs",
        }
    }
}

/// One row of a table.
pub(super) struct Line {
    pub view: RowView,
    pub offer: Offer,
    /// The row of all TinyASR packs, whose `view` is the pack in use.
    pub family: bool,
    /// The row and its button.
    pub focus: [FocusHandle; 2],
}

impl Models {
    /// What the button of `row` offers now, on this computer or on the picked server.
    pub(super) fn offer(&self, row: &Row) -> Offer {
        let id = &row.entry.id;
        let speech = row.entry.kind == ModelKind::Speech;
        let failed = |server: bool| {
            self.notice
                .as_ref()
                .and_then(|notice| notice.retry.as_ref())
                .is_some_and(|retry| &retry.id == id && retry.server == server)
        };
        if let Some((state, busy)) = self.remote_state(row) {
            return match (state, busy) {
                (_, Some(word)) => Offer::Busy(word),
                (ModelState::NotDownloaded, _) if failed(true) => Offer::Retry,
                (ModelState::NotDownloaded, _) => Offer::Get,
                _ if !speech => Offer::Downloaded,
                _ if self.remote_default().as_ref() == Some(id) => Offer::InUse,
                _ => Offer::Use,
            };
        }
        match row.state {
            ModelState::Downloading { .. } => Offer::Cancel {
                percent: row.state.percent(),
                update: row.updating,
            },
            ModelState::Verifying => Offer::Busy("Checking"),
            _ if self.downloads.update_stopped(id) => Offer::Update,
            ModelState::Failed => Offer::Retry,
            ModelState::NotDownloaded if failed(false) => Offer::Retry,
            ModelState::NotDownloaded => Offer::Get,
            ModelState::Ready if speech && &self.effective() == id => Offer::InUse,
            ModelState::Ready if speech => Offer::Use,
            ModelState::Ready if row.entry.kind != ModelKind::Cleanup => Offer::Downloaded,
            // A cleanup service outside this computer cleans first, so no local model is in use.
            ModelState::Ready if self.storage.settings.remote().routes_online_cleanup() => {
                Offer::Downloaded
            }
            ModelState::Ready if self.active_cleanup().as_ref() == Some(id) => Offer::InUse,
            ModelState::Ready => Offer::Use,
        }
    }

    /// A press on the button of row `index` of [`Models::all_rows`].
    pub(super) fn take(
        &mut self,
        index: usize,
        offer: &Offer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        let (id, kind) = (row.entry.id.clone(), row.entry.kind);
        let server = self.remote().is_some();
        let done = match offer {
            Offer::Packs => {
                self.open_packs(window, cx);
                Ok(())
            }
            Offer::Get | Offer::Update | Offer::Retry if server => self.remote_download(&id, cx),
            Offer::Update => {
                self.update_files(&id, cx);
                Ok(())
            }
            Offer::Get | Offer::Retry => self.download(&id, cx),
            Offer::Cancel { .. } => self.cancel(&id, cx),
            Offer::Use if kind == ModelKind::Cleanup => self.use_for_cleanup(&id, cx),
            Offer::Use if server => self.remote_select(&id, cx),
            Offer::Use if self.rows[index].entry.is_tinyasr() => self.use_pack(index, cx),
            Offer::Use => self.select(&id, cx),
            Offer::Busy(_) | Offer::InUse | Offer::Downloaded => Ok(()),
        };
        // A refused action shows its reason. A refused download has set its own notice.
        if let Err(error) = done
            && self.notice.is_none()
        {
            self.set_notice("MODEL_ACTION_FAILED", error);
            cx.notify();
        }
    }

    /// Turns AI cleanup on with the model `id` of this computer.
    fn use_for_cleanup(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        use serde_json::json;
        for (key, value) in [
            ("cleanup.llm.modelId", json!(id)),
            ("cleanup.llm.provider", json!("local")),
            ("cleanup.llm.enabled", json!(true)),
        ] {
            self.storage
                .settings
                .set(key, value)
                .map_err(|error| error.to_string())?;
        }
        hook::record_event("models", &format!("cleanup {id}"));
        cx.notify();
        Ok(())
    }

    /// The rows of the language packs, when there is more than one to pick from.
    pub(super) fn pack_rows(&self) -> Vec<usize> {
        let packs: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.entry.is_tinyasr())
            .map(|(index, _)| index)
            .collect();
        if packs.len() > 1 { packs } else { Vec::new() }
    }
}

/// The lines of the table of `kind` that match the search, in the order of `sort`.
pub(super) fn lines(models: &Models, kind: ModelKind) -> Vec<Line> {
    let query = models.query();
    let used = models
        .remote_default()
        .unwrap_or_else(|| models.effective());
    let packs = models.pack_rows();
    let mut lines: Vec<Line> = models
        .rows
        .iter()
        .enumerate()
        .filter(|(index, row)| {
            row.entry.kind == kind
                && !packs.contains(index)
                // A server holds speech and cleanup models, never voices.
                && (models.remote().is_none() || models.remote_state(row).is_some())
                && (query.trim().is_empty()
                    || search::matches(row, query, models.display_bytes(row)))
        })
        .map(|(index, row)| Line {
            offer: models.offer(row),
            focus: [row.focus[INFO].clone(), row.focus[PRIMARY].clone()],
            view: row_view(index, row, &used, models),
            family: false,
        })
        .collect();
    if kind == ModelKind::Speech {
        lines.extend(family(models, &packs, &used));
    }
    arrange(&mut lines, models.sort(), |line| Keys {
        name: &line.view.name,
        meters: line.view.meters,
        bytes: line.view.bytes,
    });
    lines
}

/// The one row of all the packs, while the search matches any of them.
fn family(models: &Models, packs: &[usize], used: &str) -> Option<Line> {
    let query = models.query();
    let found: Vec<usize> = packs
        .iter()
        .copied()
        .filter(|&index| {
            let row = &models.rows[index];
            search::matches(row, query, row.entry.bytes())
        })
        .collect();
    let lead = *found
        .iter()
        .find(|&&index| models.rows[index].entry.id == used)
        .or_else(|| {
            found
                .iter()
                .find(|&&index| models.rows[index].entry.default)
        })
        .or_else(|| found.first())?;
    let mut view = row_view(lead, &models.rows[lead], used, models);
    let loading = packs.iter().find_map(|&index| {
        let row = &models.rows[index];
        let name = &row.entry.name;
        match models.offer(row) {
            Offer::Cancel {
                percent: Some(percent),
                ..
            } => Some(format!("Getting {name}, {percent}%")),
            Offer::Cancel { percent: None, .. } => Some(format!("Getting {name}")),
            _ => None,
        }
    });
    view.default =
        models.rows[lead].entry.id == used && models.offer(&models.rows[lead]) == Offer::InUse;
    view.detail = match (loading, found.len()) {
        (Some(loading), _) => loading,
        (_, 1) if !query.trim().is_empty() => format!("{} matches", view.name),
        (_, count) if !query.trim().is_empty() => format!("{count} language packs match"),
        _ if view.default => format!("{}, {} packs", view.name, packs.len()),
        _ => format!("{} language packs", packs.len()),
    };
    view.name = "TinyASR".to_owned();
    view.state = ModelState::Ready;
    view.new = false;
    Some(Line {
        view,
        offer: Offer::Packs,
        family: true,
        focus: models.packs.opener.clone(),
    })
}

/// The title of the card of `kind`, and what the models in it are for.
fn section_text(kind: ModelKind) -> (&'static str, &'static str) {
    match kind {
        ModelKind::Speech => (
            "Speech to text",
            "Each model says which languages it knows and if it can translate.",
        ),
        ModelKind::Cleanup => (
            "Text cleanup",
            "Fixes grammar and punctuation when AI cleanup is on.",
        ),
        ModelKind::Voice => ("Text to speech", "Reads text and files aloud."),
        ModelKind::VoiceExtra => (
            "NeuTTS add-ons",
            "Optional parts of NeuTTS. To make a voice from a recording, get the voice encoder.",
        ),
        ModelKind::Speakers => ("Speaker labels", "Tells who said what in a meeting."),
    }
}

/// The card of one kind: its title, then the table. The names of the columns stay in sight
/// while the rows scroll under them. A single model needs none.
pub(super) fn section(
    palette: Palette,
    models: &Entity<Models>,
    kind: ModelKind,
    lines: Vec<Line>,
    cx: &App,
) -> AnyElement {
    let (title, about) = section_text(kind);
    let me = models.read(cx);
    let headed = me.of_kind(kind).1.len() > 1;
    let rated = matches!(kind, ModelKind::Speech | ModelKind::Cleanup);
    let mut list = div().relative().flex().flex_col().w_full();
    if headed {
        list = list.pt(px(HEAD_HEIGHT));
    }
    for (place, line) in lines.into_iter().enumerate() {
        if place > 0 || !headed {
            list = list.child(ui::line(palette));
        }
        list = list.child(row(palette, models, line, rated));
    }
    if headed {
        let slot = ModelKind::ALL
            .iter()
            .position(|other| *other == kind)
            .unwrap_or(0);
        let handles = &me.heads[slot * HEADS..(slot + 1) * HEADS];
        let head = head(palette, models, kind, me.sort(), rated, handles);
        list = list.child(ui::pinned(HEAD_HEIGHT, palette.group, head));
    }
    ui::group_frame(hook::id("models", &format!("list.{}", kind.key())), palette)
        .child(ui::card_head(
            palette,
            hook::id("models", &format!("heading.{}", kind.key())),
            title,
            about,
            None,
        ))
        .child(list)
        .into_any_element()
}

/// The names of the columns. A click on one sorts by it, and the arrow shows which way.
fn head(
    palette: Palette,
    models: &Entity<Models>,
    kind: ModelKind,
    sort: Sort,
    rated: bool,
    handles: &[FocusHandle],
) -> impl IntoElement {
    let cell = |column: Column| {
        let id = hook::id("models", &format!("sort.{}.{}", kind.key(), column.key()));
        let on = sort.column == column;
        let label = if on {
            format!("Sort by {}, {}", column.title(), sort.words())
        } else {
            format!("Sort by {}", column.title())
        };
        let arrow = on.then(|| {
            svg()
                .path(
                    if sort.rising {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    }
                    .path(),
                )
                .size(px(size::GLYPH))
                .flex_none()
                .text_color(palette.label)
        });
        let size = column == Column::Size;
        let (before, after) = if size { (arrow, None) } else { (None, arrow) };
        let models = models.clone();
        // The fill reaches past the word on both sides, and the word keeps the line of its column.
        let reach = space::XS + space::XXS;
        let hover = ui::hover_fill(&id, palette.hover(), radius::BUTTON);
        let button = div()
            .id(id)
            .test_support()
            .role(Role::Button)
            .aria_label(label)
            .relative()
            .flex()
            .items_center()
            .gap(px(space::XXS))
            .h(px(size::MENU_ROW_HEIGHT))
            .px(px(reach))
            .rounded(px(radius::BUTTON))
            .whitespace_nowrap()
            .text_token(SECONDARY)
            .text_color(if on {
                palette.label
            } else {
                palette.label_secondary
            })
            .cursor_pointer()
            .track_focus(&handles[column as usize])
            .focus_visible(move |style| style.bg(palette.focus()))
            .active(move |style| style.bg(palette.focus()))
            .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                models.update(cx, |models, cx| models.sort_by(column, cx));
            })
            .child(hover)
            .children(before)
            .child(column.title())
            .children(after);
        let place = div().flex().items_center();
        if size {
            place.justify_end().mr(px(-reach)).child(button)
        } else {
            place.ml(px(-reach)).child(button)
        }
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .h(px(HEAD_HEIGHT))
        .bg(palette.group)
        .block_mouse_except_scroll()
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(space::MD))
                .px(px(size::ROW_PADDING))
                .child(div().flex_1().min_w_0().flex().child(cell(Column::Model)))
                .children(rated.then(|| {
                    div()
                        .flex_none()
                        .w(px(ACCURACY_WIDTH))
                        .child(cell(Column::Accuracy))
                }))
                .children(rated.then(|| {
                    div()
                        .flex_none()
                        .w(px(SPEED_WIDTH))
                        .child(cell(Column::Speed))
                }))
                .child(
                    div()
                        .flex_none()
                        .w(px(SIZE_WIDTH))
                        .child(cell(Column::Size)),
                )
                .child(div().flex_none().w(px(SLOT_WIDTH))),
        )
        .child(ui::line(palette))
}

/// The icon of the company behind the model, on a tile. The name beside it says the same, so it
/// has no label of its own.
fn tile(palette: Palette, name: &str, side: f32) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(px(radius::SELECTION))
        .bg(palette.control)
        .child(
            svg()
                .path(crate::assets::model_icon(name))
                .size(px((side * 0.55).round()))
                .flex_none()
                .text_color(palette.label),
        )
}

fn row(palette: Palette, models: &Entity<Models>, line: Line, rated: bool) -> AnyElement {
    let Line {
        view,
        offer,
        family,
        focus,
    } = line;
    let index = view.index;
    let id = hook::indexed("models", "row", index);
    let part = |part: &str| hook::indexed("models", part, index);
    let logo = if family { "TinyASR " } else { &view.name };
    // The button says that a model downloads or is checked. The word says what a word has to say.
    let word = if family {
        view.default.then(|| in_use(palette))
    } else {
        match view.state {
            ModelState::Failed => state_word(palette, view.state, false, false),
            ModelState::Downloading { .. } if view.updating => {
                Some(("Updating".to_owned(), palette.label_secondary))
            }
            _ => None,
        }
    };
    let name_line = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(ui::tooltip_if_cut(
            ui::title(palette)
                .id(part("name"))
                .test_support()
                .child(view.name.clone()),
            view.name.clone(),
        ))
        .children(view.new.then(|| etched_badge(palette, part("new"), "New")))
        .children(word.map(|(text, tone)| {
            div()
                .id(part("state"))
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .flex_none()
                .whitespace_nowrap()
                .text_token(SECONDARY)
                .text_color(tone)
                .child(text)
        }));
    let detail = ui::tooltip_if_cut(
        ui::secondary(palette)
            .id(part("detail"))
            .test_support()
            .w_full()
            .child(view.detail.clone()),
        view.detail.clone(),
    );
    let label = if family {
        "Language packs of TinyASR".to_owned()
    } else {
        format!("Details of {}", view.name)
    };
    let open = {
        let models = models.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| {
                if family {
                    models.open_packs(window, cx);
                } else {
                    models.open_details(index, window, cx);
                }
            });
        }
    };
    let (accuracy, speed) = match view.meters {
        Some((accuracy, speed)) => (
            Some(dots(palette, part("accuracy"), Meter::Accuracy, accuracy)),
            Some(dots(palette, part("speed"), Meter::Speed, speed)),
        ),
        None => (None, None),
    };
    let button_id = if family {
        hook::id("models", "packs")
    } else {
        part(offer.part())
    };
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .w_full()
        .flex_none()
        .h(px(ROW_HEIGHT))
        .px(px(size::ROW_PADDING))
        .text_token(BODY)
        .text_color(palette.label)
        .child(ui::row_fill(&id, palette, Some(&focus[0])))
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .track_focus(&focus[0])
        .cursor_pointer()
        .on_click(open)
        .child(tile(palette, logo, TILE))
        .child(
            ui::text_column()
                .gap(px(1.0))
                .child(name_line)
                .child(detail),
        )
        .children(rated.then(|| div().flex_none().w(px(ACCURACY_WIDTH)).children(accuracy)))
        .children(rated.then(|| div().flex_none().w(px(SPEED_WIDTH)).children(speed)))
        .child(
            ui::value(palette)
                .id(part("size"))
                .test_support()
                .w(px(SIZE_WIDTH))
                .text_right()
                .child(format_size(view.bytes)),
        )
        .child(slot(
            palette, models, button_id, index, &view.name, offer, &focus[1],
        ))
        .into_any_element()
}

fn in_use(palette: Palette) -> (String, gpui_kit::Rgba) {
    ("In use".to_owned(), palette.success)
}

/// The button of a row. It is as wide and as high in every state, so nothing beside it moves,
/// and it keeps its focus handle, so the focus stays when the state changes under the finger.
pub(super) fn slot(
    palette: Palette,
    models: &Entity<Models>,
    id: SharedString,
    index: usize,
    name: &str,
    offer: Offer,
    focus: &FocusHandle,
) -> AnyElement {
    let label = offer.label(name);
    let text = offer.text();
    let element = div()
        .id(id.clone())
        .test_support()
        .aria_label(label.clone())
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XS + space::XXS))
        .w(px(SLOT_WIDTH))
        .h(px(size::BUTTON_HEIGHT))
        .rounded(px(radius::BUTTON))
        .whitespace_nowrap()
        .text_token(BUTTON)
        .track_focus(focus)
        .focus_visible(move |style| style.bg(palette.focus()));
    if matches!(offer, Offer::InUse | Offer::Downloaded) {
        let tone = if offer == Offer::InUse {
            in_use(palette).1
        } else {
            palette.label_secondary
        };
        return element
            .role(Role::Status)
            .text_color(tone)
            .child(text)
            .into_any_element();
    }
    let enabled = !matches!(offer, Offer::Busy(_));
    hook::mark_disabled(&id, !enabled);
    let tone = if enabled {
        palette.label
    } else {
        palette.label_tertiary
    };
    let mut element = element
        .role(Role::Button)
        .bg(palette.control)
        .text_color(tone);
    if let Offer::Cancel { percent, .. } = offer {
        let done = percent.unwrap_or(0) as f32 / 100.0;
        element = element.child(progress(palette, done));
    }
    let icon = offer.icon();
    if enabled {
        let models = models.clone();
        let cancel = matches!(offer, Offer::Cancel { .. });
        element = element
            .child(ui::hover_fill(&id, palette.hover(), radius::BUTTON))
            .cursor_pointer()
            .active(move |style| style.bg(palette.focus()))
            .on_click(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                // The row under the button opens the details.
                cx.stop_propagation();
                models.update(cx, |models, cx| models.take(index, &offer, window, cx));
            });
        if cancel {
            element = ui::tooltip(element, "Cancel");
        }
    }
    let element = element
        .children(icon.map(|icon| {
            svg()
                .path(icon.path())
                .size(px(size::QUIET_ICON))
                .flex_none()
                .text_color(tone)
        }))
        .child(text);
    ui::announced(element, !enabled).into_any_element()
}

/// How far the download is, as a fill inside the button. The part that shows is cut from a whole
/// button, so it keeps the round corners at its left.
fn progress(palette: Palette, done: f32) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .h_full()
        .w(relative(done.clamp(0.0, 1.0)))
        .overflow_hidden()
        .child(
            div()
                .w(px(SLOT_WIDTH))
                .h_full()
                .rounded(px(radius::BUTTON))
                .bg(palette.focus()),
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Meter {
    Accuracy,
    Speed,
}

/// Five dots with `halves` half dots filled: accuracy in the accent color, speed in gray.
pub(super) fn dots(
    palette: Palette,
    id: SharedString,
    meter: Meter,
    halves: u8,
) -> impl IntoElement + use<> {
    let (names, fill) = match meter {
        Meter::Accuracy => (("Accuracy", ACCURACY), palette.accent),
        Meter::Speed => (("Speed", SPEED), palette.label_secondary),
    };
    super::panel::meter(palette, id, names, halves, fill, (false, size::QUIET_ICON))
}

/// What one of the two cards on top says.
struct InUseCard {
    key: &'static str,
    name: String,
    about: String,
    /// The rating and the size. An online service has none.
    facts: Option<(Option<(u8, u8)>, u64)>,
}

/// The model that writes your speech down and the one that cleans the text, side by side.
pub(super) fn in_use_cards(palette: Palette, models: &Models) -> AnyElement {
    let cards = [Some(speech_card(models)), cleanup_card(models)];
    div()
        .flex()
        .gap(px(size::CARD_GAP))
        .w_full()
        .children(
            cards
                .into_iter()
                .flatten()
                .map(|card| div().flex_1().min_w_0().child(card_of(palette, card))),
        )
        .into_any_element()
}

fn card_of(palette: Palette, card: InUseCard) -> AnyElement {
    let id = |part: &str| hook::id("models", &format!("card.{}{part}", card.key));
    let (meters, bytes) = card.facts.map_or((None, None), |(meters, bytes)| {
        (meters, Some(format_size(bytes)))
    });
    // A service outside this computer has no rating and no size. Its rows stay, so the two
    // cards keep one height.
    let missing = || ui::value(palette).child("Not available").into_any_element();
    let rate = |meter: Meter, halves: Option<u8>, part: &str| {
        halves.map_or_else(missing, |halves| {
            dots(palette, id(part), meter, halves).into_any_element()
        })
    };
    let rows = [
        (
            ".accuracy.row",
            "Accuracy",
            rate(Meter::Accuracy, meters.map(|m| m.0), ".accuracy"),
        ),
        (
            ".speed.row",
            "Speed",
            rate(Meter::Speed, meters.map(|m| m.1), ".speed"),
        ),
        (
            ".size.row",
            "Size on disk",
            bytes.map_or_else(missing, |bytes| {
                ui::value(palette)
                    .text_color(palette.label)
                    .child(bytes)
                    .into_any_element()
            }),
        ),
    ];
    let mut frame = ui::group_frame(id(""), palette).child(
        div()
            .flex()
            .items_center()
            .gap(px(space::MD))
            .px(px(size::ROW_PADDING))
            .pt(px(size::CARD_GAP))
            .pb(px(space::MD))
            .child(
                ui::text_column()
                    .gap(px(space::XS))
                    .child(ui::tooltip_if_cut(
                        div()
                            .id(id(".name"))
                            .test_support()
                            .role(Role::Heading)
                            .aria_label(card.name.clone())
                            .text_token(TOOLBAR_TITLE)
                            .text_color(palette.label)
                            .truncate_tight()
                            .child(card.name.clone()),
                        card.name.clone(),
                    ))
                    .child(ui::tooltip_if_cut(
                        ui::title(palette)
                            .id(id(".about"))
                            .test_support()
                            .aria_label(card.about.clone())
                            .text_color(palette.label_secondary)
                            .child(card.about.clone()),
                        card.about.clone(),
                    )),
            )
            .child(tile(palette, &card.name, CARD_TILE)),
    );
    for (part, title, value) in rows {
        frame = frame
            .child(ui::line(palette))
            .child(ui::card_row(palette, id(part), title, value));
    }
    frame.pb(px(space::SM)).into_any_element()
}

/// The rating and the size of `row`.
fn facts(models: &Models, row: &Row) -> Option<(Option<(u8, u8)>, u64)> {
    let meters = row
        .entry
        .info
        .as_ref()
        .map(|info| (info.accuracy, info.speed));
    Some((meters, models.display_bytes(row)))
}

/// Why a model of this computer is not ready, in place of the "In use" line.
fn not_ready(row: &Row) -> Option<&'static str> {
    match row.state {
        ModelState::Ready => None,
        ModelState::NotDownloaded => Some("Not downloaded yet"),
        ModelState::Downloading { .. } if row.updating => Some("Updating"),
        ModelState::Downloading { .. } => Some("Downloading"),
        ModelState::Verifying => Some("Checking the file"),
        ModelState::Failed => Some("File damaged"),
    }
}

fn speech_card(models: &Models) -> InUseCard {
    let place = models.speech_place();
    let key = "speech";
    let (id, about) = match place {
        super::in_use::Place::Endpoint { name, model } => {
            return InUseCard {
                key,
                about: format!("In use for speech to text on {name}"),
                name: model.unwrap_or(name),
                facts: None,
            };
        }
        super::in_use::Place::Server { name, model } => (
            model.unwrap_or_else(|| models.effective()),
            format!("In use for speech to text on {name}"),
        ),
        super::in_use::Place::Local => {
            let id = models.effective();
            let about = models
                .row(&id)
                .and_then(not_ready)
                .unwrap_or("In use for speech to text");
            (id, about.to_owned())
        }
        super::in_use::Place::Nothing => (
            models.effective(),
            hushpen_core::remote::Refusal::NoReadyDevice
                .message()
                .to_owned(),
        ),
    };
    let row = models.row(&id);
    InUseCard {
        key,
        name: row.map_or_else(|| id.clone(), |row| row.entry.name.clone()),
        about,
        facts: row.and_then(|row| facts(models, row)),
    }
}

/// The card of the cleanup model, or nothing on a computer that is offered none.
fn cleanup_card(models: &Models) -> Option<InUseCard> {
    let key = "cleanup";
    if let Some((name, model)) = models.online_cleanup() {
        return Some(InUseCard {
            key,
            about: format!("In use for text cleanup on {name}"),
            name: model.unwrap_or_else(|| "Online cleanup".to_owned()),
            facts: None,
        });
    }
    let row = models.chosen_cleanup()?;
    let about = if !models.cleanup_on() {
        "Not in use: AI cleanup is off".to_owned()
    } else if let Some(server) = models.cleanup_server() {
        format!("In use for text cleanup on {server}")
    } else {
        not_ready(row)
            .unwrap_or("In use for text cleanup")
            .to_owned()
    };
    Some(InUseCard {
        key,
        name: row.entry.name.clone(),
        about,
        facts: facts(models, row),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offer_has_its_own_words() {
        let offers = [
            Offer::Get,
            Offer::Update,
            Offer::Retry,
            Offer::Cancel {
                percent: None,
                update: false,
            },
            Offer::Cancel {
                percent: Some(42),
                update: true,
            },
            Offer::Busy("Checking"),
            Offer::Use,
            Offer::InUse,
            Offer::Downloaded,
            Offer::Packs,
        ];
        let words: Vec<String> = offers.iter().map(Offer::text).collect();
        assert_eq!(
            words,
            [
                "Get",
                "Update",
                "Retry",
                "Starting",
                "42%",
                "Checking",
                "Use",
                "In use",
                "Downloaded",
                "Language packs"
            ]
        );
        assert_eq!(offers[4].label("Voice"), "Cancel the update of Voice");
        assert_eq!(offers[2].label("Voice"), "Download Voice again");
    }
}
