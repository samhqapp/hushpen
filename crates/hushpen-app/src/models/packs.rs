//! The language packs of TinyASR: a sheet with a search field and one row for each pack, the
//! pack in use first. Esc clears the search, then closes the sheet.

use super::panel::{format_size, languages_text};
use super::table::{Meter, Offer, dots, slot};
use super::{INFO, ModelState, Models, PRIMARY, Row};
use crate::theme::{self, BODY, Palette, SECONDARY, StyledType, TOOLBAR_TITLE, size, space};
use crate::ui::{self, Kind};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use hushpen_core::catalog::Languages;
use hushpen_core::language;
use serde_json::json;

const LANGUAGE: &str = "dictation.language";

/// The sheet leaves this much of the window, and its own title and buttons, outside the list.
const AROUND_LIST: f32 = 200.0;
const LIST_HEIGHT: (f32, f32) = (220.0, 420.0);

pub(super) struct Packs {
    open: bool,
    query: String,
    /// The rows as the sheet opened, so a press on Get or Use moves none of them.
    order: Vec<usize>,
    /// What a press on Use changed besides the model.
    note: Option<String>,
    field: Option<Entity<InputState>>,
    trap: FocusHandle,
    done: FocusHandle,
    /// The row of the packs on the page, and its button.
    pub opener: [FocusHandle; 2],
}

impl Packs {
    pub(super) fn new(cx: &mut App) -> Self {
        let stop = |cx: &mut App| cx.focus_handle().tab_stop(true);
        Self {
            open: false,
            query: String::new(),
            order: Vec::new(),
            note: None,
            field: None,
            trap: cx.focus_handle(),
            done: stop(cx),
            opener: [stop(cx), stop(cx)],
        }
    }

    pub(super) fn state_json(&self) -> serde_json::Value {
        json!({"open": self.open, "query": self.query, "note": self.note})
    }
}

/// Whether every word of `query` is in the name of the pack or in one of its languages.
fn matches(row: &Row, query: &str) -> bool {
    let names = format!("{} {}", row.entry.name, languages_text(row.entry.languages));
    let names = names.to_lowercase();
    query
        .split_whitespace()
        .all(|word| names.contains(&word.to_lowercase()))
}

impl Models {
    pub(super) fn attach_packs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Search languages"));
        cx.subscribe_in(&field, window, |me, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                me.packs.query = input.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        self.packs.field = Some(field);
    }

    /// Opens the sheet with the caret in its search. A search of the page that names a language
    /// goes on in it.
    pub(super) fn open_packs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let used = self.remote_default().unwrap_or_else(|| self.effective());
        let mut order = self.pack_rows();
        order.sort_by_key(|&index| {
            let row = &self.rows[index];
            let state = self.remote_state(row).map_or(row.state, |(state, _)| state);
            let rank = if row.entry.id == used {
                0
            } else {
                1 + u8::from(state == ModelState::NotDownloaded)
            };
            (rank, row.entry.name.to_lowercase())
        });
        let query = self.query().trim().to_owned();
        let found = order
            .iter()
            .filter(|&&index| matches(&self.rows[index], &query))
            .count();
        let query = if found == 0 || found == order.len() {
            String::new()
        } else {
            query
        };
        self.packs.order = order;
        self.packs.open = true;
        self.packs.note = None;
        self.set_pack_query(&query, window, cx);
        match &self.packs.field {
            Some(field) => window.focus(&field.focus_handle(cx), cx),
            None => window.focus(&self.packs.done, cx),
        }
        hook::record_event("models", "packs open");
        cx.notify();
    }

    fn set_pack_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        query.clone_into(&mut self.packs.query);
        if let Some(field) = &self.packs.field {
            field.update(cx, |input, cx| {
                input.set_value(query.to_owned(), window, cx)
            });
        }
        cx.notify();
    }

    fn close_packs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.packs.open) {
            return;
        }
        window.focus(&self.packs.opener[1], cx);
        hook::record_event("models", "packs closed");
        cx.notify();
    }

    /// Closes the sheet without moving focus, for a view change that hides it.
    pub fn dismiss_packs(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.packs.open) {
            cx.notify();
        }
    }

    pub fn packs_open(&self) -> bool {
        self.packs.open
    }

    /// Uses the pack of row `index` for dictation. The dictation language picks the pack, so a
    /// language that the pack does not know changes with it, and the sheet says so.
    pub(super) fn use_pack(&mut self, index: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let entry = self.rows[index].entry.clone();
        self.select(&entry.id, cx)?;
        self.packs.note = None;
        let set = |key: &str| {
            self.storage
                .settings
                .set(LANGUAGE, json!(key))
                .map_err(|error| error.to_string())
        };
        if self.effective() == entry.id {
            return Ok(());
        }
        let next = match entry.languages {
            Languages::TinyAsr([only]) if language::is_setting_value(only) => only,
            _ => language::AUTO,
        };
        set(next)?;
        // Another pack can lead for a language that two of them know.
        if self.effective() != entry.id {
            set(language::AUTO)?;
        }
        let now = language::label(&self.language());
        self.packs.note = Some(format!("Dictation language is now {now}."));
        self.load_active();
        hook::record_event("models", &format!("language {}", self.language()));
        cx.notify();
        Ok(())
    }
}

/// The sheet, or nothing while it is closed.
pub fn render(models: &Entity<Models>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !models.read(cx).packs.open {
        return None;
    }
    let id = |name: &str| hook::id("models", &format!("packs.{name}"));
    let arrival = motion::enter(id("arrival"), motion::BASE, window, cx);
    let outer = ui::scroll_handle(id("place"), window, cx);
    let scroll = ui::scroll_handle(id("list.place"), window, cx);
    let height = f32::from(window.viewport_size().height) * 0.9 - AROUND_LIST;
    let height = height.clamp(LIST_HEIGHT.0, LIST_HEIGHT.1);
    let palette = theme::palette(cx);
    let me = models.read(cx);
    let packs = &me.packs;
    let shown: Vec<usize> = packs
        .order
        .iter()
        .copied()
        .filter(|&index| matches(&me.rows[index], &packs.query))
        .collect();
    let mut rows = div().flex().flex_col().w_full();
    if shown.is_empty() {
        rows = rows.child(
            div()
                .id(id("empty"))
                .test_support()
                .role(Role::Status)
                .p(px(size::ROW_PADDING))
                .text_token(BODY)
                .text_color(palette.label_secondary)
                .child(format!("No language pack matches \"{}\"", packs.query)),
        );
    }
    for (place, index) in shown.into_iter().enumerate() {
        if place > 0 {
            rows = rows.child(ui::line(palette));
        }
        rows = rows.child(row(palette, models, me, index));
    }
    let list = ui::group_frame(id("list"), palette).h(px(height)).child(
        div()
            .id(id("list.scroll"))
            .test_support()
            .relative()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(rows)
            .child(ui::card_fade(&scroll, palette.group)),
    );
    let done = {
        let models = models.clone();
        move |window: &mut Window, cx: &mut App| {
            models.update(cx, |me, cx| me.close_packs(window, cx));
        }
    };
    let on_key = {
        let models = models.clone();
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() != "escape" {
                return;
            }
            models.update(cx, |me, cx| {
                if me.packs.query.is_empty() {
                    me.close_packs(window, cx);
                } else {
                    me.set_pack_query("", window, cx);
                }
            });
            cx.stop_propagation();
        }
    };
    let sheet = ui::Sheet {
        id: id("sheet"),
        scrim: id("scrim"),
        scroll: outer,
        label: "TinyASR language packs".into(),
        header: header(palette, me).into_any_element(),
        body: vec![list.into_any_element()],
        footer: div()
            .flex()
            .items_center()
            .gap(px(space::MD))
            .child(
                ui::secondary(palette)
                    .id(id("note"))
                    .test_support()
                    .role(Role::Status)
                    .flex_1()
                    .min_w_0()
                    .children(packs.note.clone()),
            )
            .child(ui::button(
                palette,
                id("done"),
                "Done",
                Kind::Default,
                Some(&packs.done),
                true,
                done,
            ))
            .into_any_element(),
    };
    Some(ui::sheet(palette, sheet, &packs.trap, arrival, on_key))
}

/// The title, how many packs there are and how large they are, and the search.
fn header(palette: Palette, me: &Models) -> impl IntoElement {
    let sizes = || me.packs.order.iter().map(|&i| me.rows[i].entry.bytes());
    let (low, high) = (
        format_size(sizes().min().unwrap_or_default()),
        format_size(sizes().max().unwrap_or_default()),
    );
    let count = me.packs.order.len();
    let each = if low == high {
        low
    } else {
        format!("{} to {high}", low.trim_end_matches(" MB"))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(hook::id("models", "packs.title"))
                .test_support()
                .role(Role::Heading)
                .aria_label("TinyASR language packs")
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .child("TinyASR language packs"),
        )
        .child(
            div()
                .text_token(SECONDARY)
                .text_color(palette.label_secondary)
                .child(format!(
                    "{count} packs, {each} each. Get the languages you speak."
                )),
        )
        .children(me.packs.field.as_ref().map(|field| {
            div().pt(px(space::SM)).child(ui::search_field(
                palette,
                hook::id("models", "packs.search"),
                "Search language packs",
                field,
            ))
        }))
}

/// One pack: its name over its languages, its accuracy, and the same button as on the page.
fn row(palette: Palette, models: &Entity<Models>, me: &Models, index: usize) -> AnyElement {
    let row = &me.rows[index];
    let part = |part: &str| hook::indexed("models", &format!("pack.{part}"), index);
    let id = part("row");
    let name = row.entry.name.clone();
    let offer = me.offer(row);
    let detail = if offer == Offer::Retry && row.state == ModelState::Failed {
        "File damaged".to_owned()
    } else {
        languages_text(row.entry.languages)
    };
    let open = {
        let models = models.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            models.update(cx, |models, cx| models.open_details(index, window, cx));
        }
    };
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .w_full()
        .flex_none()
        .min_h(px(size::ROW_MIN_HEIGHT))
        .px(px(size::ROW_PADDING))
        .py(px(space::XS + space::XXS))
        .text_token(BODY)
        .text_color(palette.label)
        .child(ui::hover_fill(&id, palette.hover(), 0.0))
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(format!("Details of {name}"))
        .track_focus(&row.focus[INFO])
        .cursor_pointer()
        .active(move |style| style.bg(palette.hover()))
        .focus_visible(move |style| style.bg(palette.hover()))
        .on_click(open)
        .child(
            ui::text_column()
                .child(ui::tooltip_if_cut(
                    ui::title(palette)
                        .id(part("name"))
                        .test_support()
                        .child(name.clone()),
                    name.clone(),
                ))
                .child(ui::tooltip_if_cut(
                    ui::secondary(palette)
                        .id(part("detail"))
                        .test_support()
                        .child(detail.clone()),
                    detail,
                )),
        )
        .children(
            row.entry
                .info
                .as_ref()
                .map(|info| dots(palette, part("accuracy"), Meter::Accuracy, info.accuracy)),
        )
        .child(slot(
            palette,
            models,
            part("button"),
            index,
            &name,
            offer,
            &row.focus[PRIMARY],
        ))
        .into_any_element()
}
