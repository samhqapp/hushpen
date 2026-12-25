use super::Settings;
use crate::ai_cleanup::{self, PROFILE_EDITS_SETTING, PROFILE_SETTING};
use crate::settings::panel::{Page, cleanup};
use crate::theme::space;
use crate::ui::{self, Kind, Notice};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Subscription, Window,
    div, px,
};
use hushpen_core::llm_prompt::Profile;
use serde_json::json;
use std::collections::BTreeMap;

pub(super) struct ProfileActions {
    name: Option<Entity<InputState>>,
    error: Option<String>,
    add_focus: FocusHandle,
    create_focus: FocusHandle,
    cancel_focus: FocusHandle,
    pub(super) remove_focus: BTreeMap<u32, FocusHandle>,
    confirming: Option<(Profile, Subscription)>,
}

impl ProfileActions {
    pub(super) fn new(cx: &mut App) -> Self {
        let stop = |cx: &mut App| cx.focus_handle().tab_stop(true);
        Self {
            name: None,
            error: None,
            add_focus: stop(cx),
            create_focus: stop(cx),
            cancel_focus: stop(cx),
            remove_focus: BTreeMap::new(),
            confirming: None,
        }
    }
}

fn id(part: &str) -> SharedString {
    crate::hook::id("settings", &format!("cleanup.card.{part}"))
}

impl Settings {
    fn open_profile_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(name) = &self.prompt.profiles.name {
            window.focus(&name.read(cx).focus_handle(cx), cx);
            return;
        }
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Profile name"));
        cx.subscribe_in(
            &name,
            window,
            |me, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    me.prompt.profiles.error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => me.create_profile(window, cx),
                _ => {}
            },
        )
        .detach();
        window.focus(&name.read(cx).focus_handle(cx), cx);
        self.prompt.profiles.name = Some(name);
        cx.notify();
    }

    fn close_profile_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt.profiles.name = None;
        self.prompt.profiles.error = None;
        window.focus(&self.prompt.profiles.add_focus, cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(in crate::settings) fn type_profile_name(
        &mut self,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(name) = &self.prompt.profiles.name {
            name.update(cx, |name, cx| name.set_value(value.to_owned(), window, cx));
            self.prompt.profiles.error = None;
            cx.notify();
        }
    }

    fn create_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.prompt.profiles.name else {
            return;
        };
        let (profile, edits) = match ai_cleanup::add_profile(&self.storage, &input.read(cx).value())
        {
            Ok(created) => created,
            Err(error) => {
                self.prompt.profiles.error = Some(error);
                window.focus(&input.read(cx).focus_handle(cx), cx);
                cx.notify();
                return;
            }
        };
        self.set(PROFILE_EDITS_SETTING, edits, cx);
        if let Some(error) = self.notice.clone() {
            self.prompt.profiles.error = Some(error);
            return;
        }
        self.prompt.add_card_focus(profile, cx);
        if self.option_focus.len() < self.prompt.card_focus.len() {
            self.option_focus.push(cx.focus_handle().tab_stop(true));
        }
        self.close_profile_form(window, cx);
        cleanup::toggle_preview(self, profile, cx);
    }

    fn request_profile_removal(
        &mut self,
        profile: Profile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Profile::Custom(id) = profile else {
            return;
        };
        let Some(focus) = self.prompt.profiles.remove_focus.get(&id).cloned() else {
            return;
        };
        if self
            .prompt
            .profiles
            .confirming
            .as_ref()
            .is_some_and(|(candidate, _)| *candidate == profile)
        {
            self.remove_custom_profile(profile, id, window, cx);
            return;
        }
        window.focus(&focus, cx);
        let blur = cx.on_blur(&focus, window, |me, _, cx| {
            me.prompt.profiles.confirming = None;
            cx.notify();
        });
        self.prompt.profiles.confirming = Some((profile, blur));
        cx.notify();
    }

    fn remove_custom_profile(
        &mut self,
        profile: Profile,
        id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) =
            ai_cleanup::profiles(&self.storage).position(|tuned| tuned.profile == profile)
        else {
            return;
        };
        let edits = match ai_cleanup::remove_profile(&self.storage, profile) {
            Ok(edits) => edits,
            Err(error) => {
                self.notice = Some(error);
                cx.notify();
                return;
            }
        };
        let active = self.cleanup_profile() == profile;
        self.set(PROFILE_EDITS_SETTING, edits, cx);
        if self.notice.is_some() {
            return;
        }
        self.prompt.profiles.confirming = None;
        self.prompt.profiles.remove_focus.remove(&id);
        self.prompt.card_focus.remove(index);
        if self.prompt.editing == profile {
            self.dismiss_prompt(cx);
            self.prompt.return_focus = None;
        }
        if active {
            self.set(PROFILE_SETTING, json!(Profile::General.key()), cx);
        }
        cleanup::remove_preview(self, profile, cx);
        window.focus(&self.prompt.profiles.add_focus, cx);
    }
}

pub(in crate::settings) fn add_profile_row(page: &Page, cx: &mut App) -> AnyElement {
    let actions = &page.settings.read(cx).prompt.profiles;
    let add = page.settings.clone();
    let row = div().flex().flex_col().gap(px(space::SM)).child(
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(
                ui::secondary(page.palette)
                    .flex_1()
                    .min_w_0()
                    .child("You can open two profiles at the same time."),
            )
            .child(ui::button(
                page.palette,
                id("add"),
                "+ Add profile",
                Kind::Plain,
                Some(&actions.add_focus),
                true,
                move |window, cx| add.update(cx, |me, cx| me.open_profile_form(window, cx)),
            )),
    );
    let Some(name) = &actions.name else {
        return row.into_any_element();
    };
    let create = page.settings.clone();
    let cancel = page.settings.clone();
    let escape = page.settings.clone();
    let form = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                escape.update(cx, |me, cx| me.close_profile_form(window, cx));
            }
        })
        .child(div().flex_1().min_w_0().child(ui::field(
            page.palette,
            id("name"),
            "Profile name",
            name,
        )))
        .child(ui::button(
            page.palette,
            id("create"),
            "Add",
            Kind::Plain,
            Some(&actions.create_focus),
            true,
            move |window, cx| create.update(cx, |me, cx| me.create_profile(window, cx)),
        ))
        .child(ui::button(
            page.palette,
            id("cancel"),
            "Cancel",
            Kind::Plain,
            Some(&actions.cancel_focus),
            true,
            move |window, cx| cancel.update(cx, |me, cx| me.close_profile_form(window, cx)),
        ));
    let mut row = row.child(form);
    if let Some(error) = &actions.error {
        row = row.child(ui::notice_row(
            page.palette,
            id("name.error"),
            error.clone(),
            Notice::Failure,
            None,
        ));
    }
    row.into_any_element()
}

pub(in crate::settings) fn remove_profile_button(
    page: &Page,
    profile: Profile,
    cx: &mut App,
) -> AnyElement {
    let actions = &page.settings.read(cx).prompt.profiles;
    let Profile::Custom(number) = profile else {
        return div().into_any_element();
    };
    let confirming = actions
        .confirming
        .as_ref()
        .is_some_and(|(candidate, _)| *candidate == profile);
    let settings = page.settings.clone();
    ui::button(
        page.palette,
        id(&format!("{}.remove", profile.key())),
        if confirming {
            "Confirm removal"
        } else {
            "Remove"
        },
        Kind::Plain,
        actions.remove_focus.get(&number),
        true,
        move |window, cx| {
            settings.update(cx, |me, cx| me.request_profile_removal(profile, window, cx))
        },
    )
    .into_any_element()
}
