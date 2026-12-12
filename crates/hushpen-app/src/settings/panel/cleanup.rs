//! Cleanup: the rules, spoken punctuation, AI cleanup, where it runs, the local model with its
//! download status, and the profile with its prompt. The endpoint rows are in
//! [`super::endpoint`].

use super::Page;
use crate::ai_cleanup;
use crate::motion;
use crate::settings::{AiStatus, Settings, slots};
use crate::theme::{self, BODY, StyledType, size, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px, radians, svg,
};
use hushpen_core::llm_prompt::{Profile, Target, Tuned, cleanup_prompt};
use serde_json::{Map, Value};

const EXPANDED: &str = "ui.cleanupProfileCards";
const NEWEST: &str = "last.";

pub fn rules(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("cleanup.rules");
    page.toggle(
        "cleanup.rules",
        "Clean up text",
        "Fillers and stutters are removed before the text is pasted.",
        on,
        slots::RULES,
        Settings::toggle_rules,
    )
}

pub fn spoken_punctuation(page: &Page, cx: &mut App) -> AnyElement {
    let on = page
        .settings
        .read(cx)
        .stored_bool("cleanup.spokenPunctuation");
    page.toggle(
        "cleanup.spokenPunctuation",
        "Spoken punctuation",
        "Saying \"comma\" or \"period\" writes the mark.",
        on,
        slots::SPOKEN_PUNCTUATION,
        Settings::toggle_spoken_punctuation,
    )
}

pub fn ai_cleanup(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("cleanup.llm.enabled");
    page.toggle(
        "cleanup.ai",
        "AI cleanup",
        "A language model fixes self-corrections.",
        on,
        slots::AI_CLEANUP,
        Settings::toggle_ai_cleanup,
    )
}

pub fn ai_source(page: &Page, cx: &mut App) -> AnyElement {
    let provider = page.settings.read(cx).ai_provider();
    let menu = page.picker_open("cleanup.provider", cx).then(|| {
        let choices = ["local", "endpoint"]
            .into_iter()
            .map(|value| {
                (
                    value.to_owned(),
                    provider_label(value).to_owned(),
                    value == provider,
                )
            })
            .collect();
        page.options(
            "cleanup.provider",
            choices,
            &page.options,
            Settings::set_ai_provider,
        )
    });
    page.menu(
        "cleanup.provider",
        "AI source",
        "Where the model runs.",
        provider_label(provider).to_owned(),
        slots::AI_PROVIDER,
        menu,
    )
}

fn provider_label(provider: &str) -> &'static str {
    match provider {
        "endpoint" => "OpenAI-compatible endpoint",
        _ => "This computer",
    }
}

/// Local and paired workers use the chosen model. Endpoint-only routes have no model to download.
pub fn ai_model(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let (on, model, offered, status, local) = {
        let me = page.settings.read(cx);
        if !me.uses_cleanup_model() {
            return Vec::new();
        }
        (
            me.stored_bool("cleanup.llm.enabled"),
            me.ai_model(),
            me.ai_offered(),
            me.ai_status(cx),
            me.local_cleanup_allowed(),
        )
    };
    let Some(model) = model else {
        return Vec::new();
    };
    let capabilities = if ai_cleanup::family_of(&model.id).follows_instructions() {
        "Custom prompts and Command Mode"
    } else {
        "English cleanup with fixed controls"
    };
    let detail = if local {
        let size = crate::models::panel::format_size(model.bytes());
        format!("{size} · {capabilities}")
    } else {
        format!("Remote · {capabilities}")
    };
    let menu = page.picker_open("cleanup.aiModel", cx).then(|| {
        let choices = offered
            .into_iter()
            .map(|entry| {
                let selected = entry.id == model.id;
                (entry.id, entry.name, selected)
            })
            .collect();
        page.options(
            "cleanup.aiModel",
            choices,
            &page.options,
            Settings::set_ai_model,
        )
    });
    let mut rows = vec![page.menu(
        "cleanup.aiModel",
        "AI model",
        &detail,
        model.name.clone(),
        slots::AI_MODEL,
        menu,
    )];
    if !local {
        return rows;
    }
    let can_download = on && matches!(status, Some(AiStatus::NotDownloaded | AiStatus::Failed));
    let download = can_download.then(|| {
        let settings = page.settings.clone();
        ui::button(
            page.palette,
            super::settings_id("cleanup.aiDownload"),
            "Download",
            Kind::Plain,
            Some(&page.focus[slots::AI_DOWNLOAD]),
            true,
            move |_, cx| settings.update(cx, |me, cx| me.download_ai_model(cx)),
        )
        .into_any_element()
    });
    rows.push(ui::notice_row(
        page.palette,
        super::settings_id("cleanup.aiStatus"),
        status_text(status, on),
        Notice::status(matches!(status, Some(AiStatus::Failed))),
        download,
    ));
    rows
}

/// The profile pop-up: how the cleaned text reads. A profile the user changed says so.
pub fn profile(page: &Page, cx: &mut App) -> AnyElement {
    let me = page.settings.read(cx);
    let current = me.cleanup_profile();
    let target = me.cleanup_target();
    let menu = page.picker_open("cleanup.profile", cx).then(|| {
        let close = page.settings.clone();
        let menu = ui::Menu::new(super::settings_id("cleanup.profile.list"), move |cx| {
            close.update(cx, |me, cx| me.close_picker(cx))
        });
        ai_cleanup::profiles_with_labels(&me.storage)
            .zip(&page.options)
            .fold(menu, |menu, ((tuned, label), focus)| {
                let profile = tuned.profile;
                let settings = page.settings.clone();
                menu.option(
                    super::settings_id(&format!("cleanup.profile.option.{}", profile.key())),
                    label,
                    tuned.edited_for(target).then(|| "Edited".to_owned()),
                    profile == current,
                    focus,
                    move |_, cx| {
                        settings.update(cx, |me, cx| me.set_cleanup_profile(&profile.key(), cx))
                    },
                )
            })
    });
    let detail = if current == Profile::Auto {
        "Uses the destination app. Unknown apps use General."
    } else if ai_cleanup::profile_of(&me.storage, current).edited_for(target) {
        "How the cleaned text reads. Edited."
    } else {
        "How the cleaned text reads."
    };
    page.menu(
        "cleanup.profile",
        "Profile",
        detail,
        ai_cleanup::profile_label(&me.storage, current),
        slots::PROFILE,
        menu,
    )
}

pub fn prompt(page: &Page, cx: &mut App) -> AnyElement {
    let add = crate::settings::prompt::add_profile_row(page, cx);
    let (current, target, expanded, hovered, profiles) = {
        let me = page.settings.read(cx);
        let profiles = ai_cleanup::profiles_with_labels(&me.storage)
            .zip(&me.prompt.card_focus)
            .map(|((tuned, label), focus)| (tuned, focus.clone(), label))
            .collect::<Vec<_>>();
        (
            me.cleanup_profile(),
            me.cleanup_target(),
            opened_previews(me),
            me.prompt.hovered,
            profiles,
        )
    };
    let palette = page.palette;
    let mut cards = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(5.0))
        .p(px(size::ROW_PADDING))
        .child(add);
    for (tuned, (toggle, edit, select), label) in profiles {
        let profile = tuned.profile;
        let key = profile.key();
        let id = |part: &str| super::settings_id(&format!("cleanup.card.{key}.{part}"));
        let open = expanded.contains(&key);
        let active = profile == current;
        let settings = page.settings.clone();
        let press = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            settings.update(cx, |me, cx| toggle_preview(me, profile, cx));
        };
        let chevron = motion::moving(id("chevron"), f32::from(open), motion::BASE, move |at| {
            div().flex_none().w(px(23.0)).flex().justify_center().child(
                svg()
                    .path(IconName::ChevronRight.path())
                    .size(px(size::GLYPH))
                    .text_color(palette.label_secondary)
                    .with_transformation(gpui_kit::Transformation::rotate(radians(
                        at * std::f32::consts::FRAC_PI_2,
                    ))),
            )
        });
        let header = div()
            .id(id("toggle"))
            .test_support()
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(open)
            .track_focus(&toggle)
            .flex()
            .flex_1()
            .min_w_0()
            .min_h(px(31.0))
            .items_center()
            .gap(px(space::XS))
            .rounded(px(5.0))
            .focus_visible(move |style| style.bg(palette.hover()))
            .on_click(press.clone())
            .child(chevron)
            .child(
                ui::title(palette)
                    .min_w_0()
                    .text_size(px(14.0))
                    .child(label),
            );
        let mut row = div()
            .id(id("row"))
            .flex()
            .items_center()
            .pl(px(5.0))
            .pr(px(8.0))
            .gap(px(space::SM))
            .cursor_pointer()
            .on_click(press)
            .child(header);
        if tuned.edited_for(target) {
            row = row.child(ui::secondary(palette).child("Edited"));
        }
        if profile != Profile::Auto && (open || active) {
            let (button_id, focus) = if active {
                (
                    super::settings_id("cleanup.prompt"),
                    &page.focus[slots::PROMPT],
                )
            } else {
                (id("edit"), &edit)
            };
            let back = focus.clone();
            let settings = page.settings.clone();
            row = row.child(ui::button(
                palette,
                button_id,
                if target.editable_prompt() {
                    "Edit\u{2026}"
                } else {
                    "View\u{2026}"
                },
                Kind::Plain,
                Some(focus),
                true,
                move |window, cx| {
                    settings.update(cx, |me, cx| {
                        me.open_prompt(profile, back.clone(), window, cx)
                    })
                },
            ));
        }
        if active {
            row = row.child(
                ui::secondary(palette)
                    .text_size(px(12.0))
                    .text_color(palette.accent)
                    .child("✓ Selected"),
            );
        } else {
            let settings = page.settings.clone();
            row = row.child(ui::button(
                palette,
                id("use"),
                "Use",
                Kind::Plain,
                Some(&select),
                true,
                move |_, cx| {
                    settings.update(cx, |me, cx| me.set_cleanup_profile(&profile.key(), cx))
                },
            ));
        }
        if matches!(profile, Profile::Custom(_)) {
            row = row.child(crate::settings::prompt::remove_profile_button(
                page, profile, cx,
            ));
        }
        let preview_id = id("preview");
        let preview = motion::moving(id("motion"), f32::from(open), motion::BASE, move |at| {
            let area = div().overflow_hidden().flex_none();
            if at == 0.0 {
                return area;
            }
            let text = preview_text(target, &tuned);
            area.max_h(px(84.0 * at)).opacity(at).child(
                div()
                    .id(preview_id)
                    .test_support()
                    .aria_label(text.clone())
                    .text_token(BODY)
                    .line_height(px(18.0))
                    .text_color(palette.label_secondary)
                    .pl(px(32.0))
                    .pr(px(16.0))
                    .pt(px(2.0))
                    .pb(px(10.0))
                    .line_clamp(4)
                    .child(text),
            )
        });
        let settings = page.settings.clone();
        let frame = div()
            .id(id("frame"))
            .test_support()
            .role(Role::Group)
            .flex()
            .flex_col()
            .flex_none()
            .overflow_hidden()
            .rounded(px(7.0))
            .border_1()
            .border_color(if active {
                theme::faded(palette.accent, 0.48)
            } else {
                palette.separator
            })
            .on_hover(move |inside, _, cx| {
                settings.update(cx, |me, cx| {
                    let next = if *inside {
                        Some(profile)
                    } else if me.prompt.hovered == Some(profile) {
                        None
                    } else {
                        return;
                    };
                    if me.prompt.hovered != next {
                        me.prompt.hovered = next;
                        cx.notify();
                    }
                });
            })
            .child(row)
            .child(preview);
        cards = cards.child(motion::moving(
            id("hover"),
            f32::from(hovered == Some(profile)),
            motion::BASE,
            move |at| {
                frame.bg(palette
                    .content
                    .blend(palette.group)
                    .blend(theme::faded(palette.selection, at)))
            },
        ));
    }
    cards.into_any_element()
}

fn opened_previews(me: &Settings) -> Vec<String> {
    let Some(Value::Object(cards)) = me.storage.settings.get(EXPANDED) else {
        return Vec::new();
    };
    let mut open = Vec::new();
    let mut newest = None;
    for (key, value) in cards {
        if value.as_bool() != Some(true) {
            continue;
        }
        if let Some(key) = key.strip_prefix(NEWEST) {
            newest = Some(key.to_owned());
        } else if Profile::parse(&key).is_some() {
            open.push(key);
        }
    }
    // Legacy settings saved every open card, without an order.
    open.sort_by_key(|key| newest.as_ref() == Some(key));
    open.split_off(open.len().saturating_sub(2))
}

pub(in crate::settings) fn toggle_preview(
    me: &mut Settings,
    profile: Profile,
    cx: &mut Context<Settings>,
) {
    let mut open = opened_previews(me);
    let key = profile.key();
    if let Some(index) = open.iter().position(|item| item == &key) {
        open.remove(index);
    } else {
        if open.len() == 2 {
            open.remove(0);
        }
        open.push(key);
    }
    save_previews(me, open, cx);
}

pub(in crate::settings) fn remove_preview(
    me: &mut Settings,
    profile: Profile,
    cx: &mut Context<Settings>,
) {
    let mut open = opened_previews(me);
    let key = profile.key();
    open.retain(|item| item != &key);
    if me.prompt.hovered == Some(profile) {
        me.prompt.hovered = None;
    }
    save_previews(me, open, cx);
}

fn save_previews(me: &mut Settings, open: Vec<String>, cx: &mut Context<Settings>) {
    let mut cards = Map::new();
    if let Some(key) = open.last() {
        cards.insert(format!("{NEWEST}{key}"), Value::Bool(true));
    }
    cards.extend(open.into_iter().map(|key| (key, Value::Bool(true))));
    if let Err(error) = me
        .storage
        .settings
        .set_internal(EXPANDED, Value::Object(cards))
    {
        me.notice = Some(format!("Could not save the profile view. {error}"));
    }
    cx.notify();
}

fn preview_text(target: Target, tuned: &Tuned) -> String {
    if tuned.profile == Profile::Auto {
        return "Hushpen picks a profile for the destination app. For example, Mail uses Email, \
                Slack uses Message and ChatGPT uses Prompt. Unknown apps use General."
            .into();
    }
    let sent = cleanup_prompt(target, tuned, &[]);
    let prompt = match sent.control {
        Some(controls) => format!("{}\n{}", controls.line(), sent.prompt),
        None => sent.system(),
    };
    let mut preview: String = prompt.chars().take(300).collect();
    if preview.len() < prompt.len() {
        preview.push('…');
    }
    preview
}

fn status_text(status: Option<AiStatus>, on: bool) -> String {
    match status {
        None => "No AI model is available.".into(),
        Some(AiStatus::NotDownloaded) if on => {
            "Not downloaded. Dictations use the rule text until it is ready.".into()
        }
        Some(AiStatus::NotDownloaded) => "Downloads when you turn AI cleanup on.".into(),
        Some(AiStatus::Downloading(Some(percent))) => format!("Downloading {percent}%"),
        Some(AiStatus::Downloading(None)) => "Downloading".into(),
        Some(AiStatus::Verifying) => "Checking the download".into(),
        Some(AiStatus::Failed) => "The file failed its check. Download it again.".into(),
        Some(AiStatus::Preparing) => "Preparing the AI model".into(),
        Some(AiStatus::Ready) if on => "Ready".into(),
        Some(AiStatus::Ready) => "Downloaded".into(),
    }
}
