//! The sheet for a model with terms on Hugging Face: the page where the user accepts them, the
//! page that makes an access token, and the field that takes the token. It opens over whatever
//! view asked for the download.

use super::Models;
use crate::theme::{self, Palette, SECONDARY, StyledType, TOOLBAR_TITLE, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use hushpen_core::endpoint::key_is_valid;
use hushpen_core::links::HUGGING_FACE_TOKENS_URL;

/// The question that is open.
struct Ask {
    /// The model to download once there is a token.
    model: String,
    notice: Option<String>,
    /// Where focus goes when the sheet closes.
    back: Option<FocusHandle>,
}

pub(crate) struct Focus {
    pub trap: FocusHandle,
    pub page: FocusHandle,
    pub tokens: FocusHandle,
    pub remove: FocusHandle,
    pub cancel: FocusHandle,
    pub save: FocusHandle,
}

pub(super) struct Access {
    ask: Option<Ask>,
    /// Made with the window, so a library without one asks nothing.
    pub field: Option<Entity<InputState>>,
    window: Option<AnyWindowHandle>,
    pub focus: Focus,
}

impl Access {
    pub(super) fn new(cx: &mut App) -> Self {
        let stop = |cx: &mut App| cx.focus_handle().tab_stop(true);
        Self {
            ask: None,
            field: None,
            window: None,
            focus: Focus {
                trap: cx.focus_handle(),
                page: stop(cx),
                tokens: stop(cx),
                remove: stop(cx),
                cancel: stop(cx),
                save: stop(cx),
            },
        }
    }
}

const REFUSED: &str = "Hugging Face did not accept the token. Check that you accepted the terms \
     with the same account, and that the token has Read access.";

impl Models {
    /// Builds the token field, which needs a window.
    pub(super) fn attach_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Access token")
                .masked(true)
        });
        cx.subscribe_in(&field, window, |me, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                me.save_token(window, cx);
            }
        })
        .detach();
        self.access.field = Some(field);
        self.access.window = Some(window.window_handle());
    }

    /// Runs `work` in the window once the update that is running ends. A press runs inside an
    /// update of the window, which cannot be entered again.
    fn in_window(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        let window = self.access.window;
        cx.defer(move |cx: &mut App| {
            // A Wayland reopen replaces the window the field was made in.
            if let Some(window) = crate::main_window::handle(cx).or(window) {
                let _ = window.update(cx, |_, window, cx| work(window, cx));
            }
        });
    }

    pub fn has_token(&self) -> bool {
        self.storage.secrets.hugging_face_token().is_some()
    }

    /// The model whose access the sheet asks for.
    pub fn access_model(&self) -> Option<&str> {
        self.access.ask.as_ref().map(|ask| ask.model.as_str())
    }

    /// Opens the sheet for `model`. `refused` says that the saved token did not work.
    pub(super) fn ask_access(&mut self, model: &str, refused: bool, cx: &mut Context<Self>) {
        hook::record_event("models", &format!("access {model}"));
        self.access.ask = Some(Ask {
            model: model.to_owned(),
            notice: refused.then(|| REFUSED.to_owned()),
            back: None,
        });
        let trap = self.access.focus.trap.clone();
        self.in_window(cx, move |window, cx| window.focus(&trap, cx));
        cx.notify();
    }

    /// Change or Add in the details of a model with terms.
    pub(super) fn change_token(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.details().map(|row| row.entry.id.clone()) else {
            return;
        };
        self.ask_access(&id, false, cx);
        if let Some(ask) = &mut self.access.ask {
            ask.back = Some(self.sheet_focus.token.clone());
        }
    }

    pub fn close_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.access.ask.take() else {
            return;
        };
        self.empty_token_field(cx);
        if let Some(back) = ask.back {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    /// Closes the sheet without moving focus, for a view change.
    pub fn dismiss_access(&mut self, cx: &mut Context<Self>) {
        if self.access.ask.take().is_some() {
            self.empty_token_field(cx);
            cx.notify();
        }
    }

    /// The token is never shown again once the sheet is gone.
    fn empty_token_field(&self, cx: &mut Context<Self>) {
        if let Some(field) = self.access.field.clone() {
            self.in_window(cx, move |window, cx| {
                field.update(cx, |field, cx| field.set_value("", window, cx));
            });
        }
    }

    /// Keeps the token in the field, then downloads the model the sheet is for.
    pub fn save_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self
            .access
            .field
            .as_ref()
            .map(|field| field.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        let Some(ask) = &mut self.access.ask else {
            return;
        };
        // With a saved token and an empty field, the saved one gets another try.
        let kept = typed.is_empty() && self.storage.secrets.hugging_face_token().is_some();
        if !kept && !key_is_valid(&typed) {
            ask.notice = Some("Paste the token first. It is one word that starts with hf_.".into());
            cx.notify();
            return;
        }
        if !kept && let Err(error) = self.storage.secrets.set_hugging_face_token(Some(&typed)) {
            log::warn!("the Hugging Face token could not be saved: {error}");
            ask.notice = Some("The token could not be saved.".into());
            cx.notify();
            return;
        }
        let model = ask.model.clone();
        hook::record_event("models", "token saved");
        self.close_access(window, cx);
        let wanted = self
            .index_of(&model)
            .is_some_and(|index| self.rows[index].state.download(&model).is_ok());
        // A refused download sets its own notice.
        if wanted {
            let _ = self.download(&model, cx);
        }
    }

    pub fn remove_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let removed = self.storage.secrets.set_hugging_face_token(None);
        if let Some(ask) = &mut self.access.ask {
            ask.notice = removed.err().map(|error| {
                log::warn!("the Hugging Face token could not be removed: {error}");
                "The token could not be removed.".to_owned()
            });
        }
        self.empty_token_field(cx);
        window.focus(&self.access.focus.trap, cx);
        hook::record_event("models", "token removed");
        cx.notify();
    }

    fn open_access_page(&mut self, url: &str, cx: &mut Context<Self>) {
        let opened = self.opener.open_url(url);
        if let Err(error) = opened
            && let Some(ask) = &mut self.access.ask
        {
            log::warn!("the page {url} did not open: {error}");
            ask.notice = Some(format!("The page did not open. Its address is {url}"));
            cx.notify();
        }
    }
}

/// The sheet, or nothing while no model asks for access.
pub fn render(models: &Entity<Models>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    models.read(cx).access_model()?;
    let id = |name: &str| hook::id("models", &format!("access.{name}"));
    let arrival = motion::enter(id("arrival"), motion::BASE, window, cx);
    let scroll = ui::scroll_handle(id("place"), window, cx);
    let palette = theme::palette(cx);
    let me = models.read(cx);
    let ask = me.access.ask.as_ref()?;
    let field = me.access.field.as_ref()?;
    let entry = &me.rows[me.index_of(&ask.model)?].entry;
    let source = entry.info.as_ref()?.source_page.clone();
    let saved = me.has_token();
    let focus = &me.access.focus;
    let act = |act: fn(&mut Models, &mut Window, &mut Context<Models>)| {
        let models = models.clone();
        move |window: &mut Window, cx: &mut App| {
            models.update(cx, |me, cx| act(me, window, cx));
        }
    };
    let page = |url: String| {
        let models = models.clone();
        move |_: &mut Window, cx: &mut App| {
            models.update(cx, |me, cx| me.open_access_page(&url, cx));
        }
    };
    let step = |name: &str, title: &'static str, detail: &str, button: AnyElement| {
        ui::labeled_row(palette, id(name), title, Some(detail.to_owned()), button)
    };
    let mut rows = ui::same_width(None, || {
        vec![
            step(
                "terms.row",
                "1. Accept the terms",
                "Sign in to Hugging Face and accept there",
                ui::button(
                    palette,
                    id("terms"),
                    "Open Model Page",
                    Kind::Plain,
                    Some(&focus.page),
                    true,
                    page(source),
                )
                .into_any_element(),
            ),
            step(
                "create.row",
                "2. Create an access token",
                "With the same account. Read access is enough",
                ui::button(
                    palette,
                    id("create"),
                    "Open Token Page",
                    Kind::Plain,
                    Some(&focus.tokens),
                    true,
                    page(HUGGING_FACE_TOKENS_URL.to_owned()),
                )
                .into_any_element(),
            ),
            ui::field_row(
                palette,
                id("token"),
                "3. Paste the token",
                if saved {
                    "Replaces the saved one"
                } else {
                    "Sent only to Hugging Face"
                },
                field,
                None,
            ),
        ]
    });
    if let Some(notice) = &ask.notice {
        rows.push(ui::notice_row(
            palette,
            id("notice"),
            notice.clone(),
            Notice::Failure,
            None,
        ));
    }
    let on_key = {
        let close = act(Models::close_access);
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() == "escape" {
                close(window, cx);
                cx.stop_propagation();
            }
        }
    };
    let title = format!("Access to {}", entry.name);
    let ready = me.rows[me.index_of(&ask.model)?].state == super::ModelState::Ready;
    let footer = ui::same_width(None, || {
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(space::SM))
            .children(saved.then(|| {
                ui::button(
                    palette,
                    id("remove"),
                    "Remove Token",
                    Kind::Plain,
                    Some(&focus.remove),
                    true,
                    act(Models::remove_token),
                )
            }))
            .child(ui::button(
                palette,
                id("cancel"),
                "Cancel",
                Kind::Plain,
                Some(&focus.cancel),
                true,
                act(Models::close_access),
            ))
            .child(ui::button(
                palette,
                id("save"),
                if ready { "Save" } else { "Save and Download" },
                Kind::Default,
                Some(&focus.save),
                true,
                act(Models::save_token),
            ))
    });
    let sheet = ui::Sheet {
        id: id("sheet"),
        scrim: id("scrim"),
        label: title.clone().into(),
        header: header(palette, title).into_any_element(),
        body: vec![ui::group(id("steps"), palette, rows).into_any_element()],
        footer: footer.into_any_element(),
        scroll,
    };
    Some(ui::sheet(palette, sheet, &focus.trap, arrival, on_key))
}

fn header(palette: Palette, title: String) -> impl IntoElement {
    const LINE: &str = "Its maker asks you to accept the terms once before you download it.";
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(hook::id("models", "access.title"))
                .test_support()
                .role(Role::Heading)
                .aria_label(title.clone())
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .truncate_tight()
                .child(title),
        )
        .child(
            div()
                .text_token(SECONDARY)
                .text_color(palette.label_secondary)
                .child(LINE),
        )
}

#[cfg(test)]
mod tests;
