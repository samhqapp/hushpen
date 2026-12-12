//! Cleanup: the rules, spoken punctuation, AI cleanup, where it runs, the local model with its
//! download status, and the profile with its prompt. The endpoint rows are in
//! [`super::endpoint`].

use super::Page;
use crate::ai_cleanup;
use crate::motion;
use crate::settings::{AiStatus, Settings, slots};
use crate::theme::{SECONDARY, StyledType, size, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, TestSupportExt as _, div, px,
};
use hushpen_core::llm_prompt::{Profile, Target, Tuned, cleanup_prompt};
use serde_json::json;

const EXPANDED: &str = "ui.cleanupProfileCards";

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
        ai_cleanup::profiles(&me.storage)
            .zip(&page.options)
            .fold(menu, |menu, (tuned, focus)| {
                let profile = tuned.profile;
                let settings = page.settings.clone();
                menu.option(
                    super::settings_id(&format!("cleanup.profile.option.{}", profile.key())),
                    profile.label(),
                    tuned.edited_for(target).then(|| "Edited".to_owned()),
                    profile == current,
                    focus,
                    move |_, cx| {
                        settings.update(cx, |me, cx| me.set_cleanup_profile(profile.key(), cx))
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
        current.label().to_owned(),
        slots::PROFILE,
        menu,
    )
}

pub fn prompt(page: &Page, cx: &mut App) -> AnyElement {
    let me = page.settings.read(cx);
    let current = me.cleanup_profile();
    let target = me.cleanup_target();
    let expanded = me.storage.settings.get(EXPANDED).unwrap_or_default();
    let palette = page.palette;
    let mut cards = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(space::SM))
        .p(px(size::ROW_PADDING));
    for (tuned, (toggle, edit, select)) in
        ai_cleanup::profiles(&me.storage).zip(&me.prompt.card_focus)
    {
        let profile = tuned.profile;
        let key = profile.key();
        let id = |part: &str| super::settings_id(&format!("cleanup.card.{key}.{part}"));
        let open = expanded[key] == true;
        let active = profile == current;
        let settings = page.settings.clone();
        let header = ui::press_row(
            palette,
            id("toggle"),
            profile.label(),
            toggle,
            true,
            move |_, cx| {
                settings.update(cx, |me, cx| {
                    let mut cards = me.storage.settings.get(EXPANDED).unwrap_or_default();
                    cards[key] = json!(!open);
                    if let Err(error) = me.storage.settings.set_internal(EXPANDED, cards) {
                        me.notice = Some(format!("Could not save the profile view. {error}"));
                    }
                    cx.notify();
                })
            },
        )
        .flex_1()
        .min_w_0()
        .child(ui::glyph(
            palette,
            if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            },
        ))
        .child(ui::title(palette).child(profile.label()));
        let mut row = div()
            .flex()
            .items_center()
            .pr(px(size::ROW_PADDING))
            .gap(px(space::SM))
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
                (id("edit"), edit)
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
            row = row.child(ui::secondary(palette).child("Selected"));
        } else {
            let settings = page.settings.clone();
            row = row.child(ui::button(
                palette,
                id("use"),
                "Use",
                Kind::Plain,
                Some(select),
                true,
                move |_, cx| settings.update(cx, |me, cx| me.set_cleanup_profile(key, cx)),
            ));
        }
        let preview_id = id("preview");
        let preview = motion::moving(id("motion"), f32::from(open), motion::BASE, move |at| {
            let area = div().overflow_hidden().flex_none();
            if at == 0.0 {
                return area;
            }
            let text = preview_text(target, &tuned);
            area.max_h(px((4.0 * SECONDARY.size * SECONDARY.line_height
                + size::ROW_PADDING)
                * at))
                .opacity(at)
                .child(
                    div()
                        .id(preview_id)
                        .test_support()
                        .aria_label(text.clone())
                        .text_token(SECONDARY)
                        .text_color(palette.label_secondary)
                        .px(px(size::ROW_PADDING))
                        .pb(px(size::ROW_PADDING))
                        .line_clamp(4)
                        .child(text),
                )
        });
        cards = cards.child(
            ui::group_frame(id("frame"), palette)
                .flex_none()
                .child(row)
                .child(preview),
        );
    }
    cards.into_any_element()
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
