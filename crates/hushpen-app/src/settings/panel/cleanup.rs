//! Cleanup: the rules, spoken punctuation, AI cleanup, where it runs, the local model with its
//! download status, and the list of the profiles. The endpoint rows are in [`super::endpoint`].

use super::Page;
use crate::ai_cleanup;
use crate::settings::{AiStatus, Settings, slots};
use crate::theme::{SECONDARY, StyledType, size, space};
use crate::ui::{self, Kind, ListRow, Notice};
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, Styled, TestSupportExt as _,
    div, px, svg,
};
use hushpen_core::llm_prompt::{Profile, Target, Tuned};

pub fn rules(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("cleanup.rules");
    page.toggle(
        "cleanup.rules",
        "Clean up text",
        "Removes fillers and stutters",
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
        "Say \"comma\" to write a comma",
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
        "Fixes what you correct while talking",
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
        "Where AI cleanup runs",
        "",
        provider_label(provider).to_owned(),
        slots::AI_PROVIDER,
        menu,
    )
}

/// Where cleanup runs, with the way to Devices, where that is set.
pub fn ai_where(page: &Page, cx: &mut App) -> AnyElement {
    let local = page.settings.read(cx).local_cleanup_allowed();
    page.labeled(
        super::settings_id("cleanup.where.row"),
        "Device for AI cleanup",
        if local {
            "This computer"
        } else {
            "Set in Devices"
        },
        super::open_devices(page, "cleanup.where", slots::CLEANUP_SOURCE),
    )
}

fn provider_label(provider: &str) -> &'static str {
    match provider {
        "endpoint" => "OpenAI-compatible API service",
        _ => "This computer",
    }
}

/// The languages a cleanup model takes, for its row, and what it can do, for its menu.
fn facts(model: &str) -> (&'static str, &'static str) {
    if model == hushpen_core::catalog::LLM_EDIT {
        ("English only", "English only. Fixes your corrections")
    } else if ai_cleanup::family_of(model).follows_instructions() {
        (
            "All languages",
            "All languages, your own prompt, edits by voice",
        )
    } else {
        (
            "English only",
            "English only. You pick the tone and the format",
        )
    }
}

/// The name without its maker, which the Models page shows.
fn short_name(name: &str) -> String {
    let short = name.split_once(" by ").map_or(name, |(model, _)| model);
    short.to_owned()
}

/// Local and paired workers use the chosen model. Endpoint-only routes have no model to download.
pub fn ai_model(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let (model, offered, local) = {
        let me = page.settings.read(cx);
        if !me.uses_cleanup_model() {
            return Vec::new();
        }
        (me.ai_model(), me.ai_offered(), me.local_cleanup_allowed())
    };
    let Some(model) = model else {
        return Vec::new();
    };
    let (language, _) = facts(&model.id);
    let detail = if local {
        let size = crate::models::panel::format_size(model.bytes());
        format!("{size} · {language}")
    } else {
        language.to_owned()
    };
    let menu = page.picker_open("cleanup.aiModel", cx).then(|| {
        let (choices, about): (Vec<_>, Vec<_>) = offered
            .into_iter()
            .map(|entry| {
                let selected = entry.id == model.id;
                let size = crate::models::panel::format_size(entry.bytes());
                let about = (size, facts(&entry.id).1);
                ((entry.id, short_name(&entry.name), selected), about)
            })
            .unzip();
        page.options(
            "cleanup.aiModel",
            choices,
            &page.options,
            Settings::set_ai_model,
        )
        .about(about)
    });
    let mut rows = vec![page.menu(
        "cleanup.aiModel",
        "AI model",
        &detail,
        short_name(&model.name),
        slots::AI_MODEL,
        menu,
    )];
    rows.extend(ai_status(page, cx));
    rows
}

/// What a cleanup model of this computer that is not ready does now, with Download when it can.
pub fn ai_status(page: &Page, cx: &mut App) -> Option<AnyElement> {
    let (on, status) = {
        let me = page.settings.read(cx);
        me.ai_model()?;
        if !me.uses_cleanup_model() || !me.local_cleanup_allowed() {
            return None;
        }
        (me.stored_bool("cleanup.llm.enabled"), me.ai_status(cx))
    };
    if matches!(status, Some(AiStatus::Ready)) {
        return None;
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
    Some(ui::notice_row(
        page.palette,
        super::settings_id("cleanup.aiStatus"),
        status_text(status, on),
        Notice::status(matches!(status, Some(AiStatus::Failed))),
        download,
    ))
}

/// The profile as a menu, for General.
pub fn profile_menu(page: &Page, cx: &mut App) -> AnyElement {
    let me = page.settings.read(cx);
    let current = me.cleanup_profile();
    let name = ai_cleanup::profile_label(&me.storage, current);
    let choices = ai_cleanup::profiles_with_labels(&me.storage)
        .map(|(tuned, label)| (tuned.profile.key(), label, tuned.profile == current))
        .collect();
    let menu = page.picker_open("general.profile", cx).then(|| {
        page.options(
            "general.profile",
            choices,
            &page.options,
            Settings::set_cleanup_profile,
        )
    });
    page.menu("general.profile", "Profile", "", name, slots::PROFILE, menu)
}

/// What the profile is for, or the first words of a prompt the person changed.
fn cue(tuned: &Tuned, target: Target) -> String {
    if tuned.edited_for(target) {
        return if target.editable_prompt() {
            tuned
                .prompt
                .split_whitespace()
                .take(12)
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            let controls = tuned.controls;
            format!(
                "{} · {} · {}",
                controls.styling.label(),
                controls.structure.label(),
                controls.context.label()
            )
        };
    }
    match tuned.profile {
        Profile::Auto => "Follows the app you dictate into",
        Profile::General => "Clean, neutral text",
        Profile::Email => "Complete sentences for mail",
        Profile::Message => "Short and conversational",
        Profile::Prompt => "Instructions for an AI",
        Profile::Notes => "Compact lines and lists",
        Profile::Research => "Preserves terms, sources and figures",
        Profile::Writing => "Paragraphs that keep your wording",
        Profile::Custom(_) => "Based on General",
    }
    .to_owned()
}

/// When the chosen profile counts, for the line under the list.
pub fn profile_help(page: &Page, cx: &App) -> Option<String> {
    let me = page.settings.read(cx);
    if !me.stored_bool("cleanup.llm.enabled") {
        Some("Used only while AI cleanup is on.".to_owned())
    } else if me.cleanup_profile() == Profile::Auto {
        Some("Auto follows the app. Unknown apps use General.".to_owned())
    } else {
        None
    }
}

/// The profiles, one row each, and the way to add one. A click on a row picks that profile. View
/// shows what the cleanup model reads for the picked one.
pub fn profiles(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let add = crate::settings::prompt::add_profile_row(page, cx);
    let (current, target, profiles) = {
        let me = page.settings.read(cx);
        let profiles = ai_cleanup::profiles_with_labels(&me.storage)
            .zip(me.prompt.card_focus.clone())
            .collect::<Vec<_>>();
        (me.cleanup_profile(), me.cleanup_target(), profiles)
    };
    let rows = profiles
        .into_iter()
        .map(|((tuned, name), focus)| {
            let profile = tuned.profile;
            let active = profile == current;
            let settings = page.settings.clone();
            let cue = cue(&tuned, target);
            ListRow {
                id: super::settings_id(&format!("cleanup.card.{}.use", profile.key())),
                label: format!("{name}: {cue}").into(),
                focus,
                picked: Some(active),
                content: profile_line(page, &tuned, name, cue, active, target, cx),
                press: Box::new(move |_, cx| {
                    settings.update(cx, |me, cx| me.set_cleanup_profile(&profile.key(), cx))
                }),
            }
        })
        .collect();
    let list = ui::list(page.palette, rows).into_any_element();
    vec![list, add]
}

fn profile_line(
    page: &Page,
    tuned: &Tuned,
    name: String,
    cue: String,
    active: bool,
    target: Target,
    cx: &mut App,
) -> AnyElement {
    /// The names of the built-in profiles fit, so the words after them start on one line.
    const NAME: f32 = 70.0;
    let (palette, profile) = (page.palette, tuned.profile);
    let small = |text: String| {
        div()
            .text_token(SECONDARY)
            .text_color(palette.label_secondary)
            .child(text)
    };
    let check = div()
        .flex_none()
        .size(px(size::GLYPH))
        .children(active.then(|| {
            svg()
                .path(IconName::Check.path())
                .size(px(size::GLYPH))
                .text_color(palette.accent_text)
        }));
    // The two stand beside each other, so they share a width. The one of the menus in this card
    // would leave no room for the name.
    let (view, remove) = ui::same_width(None, || {
        let view = (active && profile != Profile::Auto).then(|| {
            let back = page.focus[slots::PROMPT].clone();
            let settings = page.settings.clone();
            ui::button(
                palette,
                super::settings_id("cleanup.prompt"),
                "View",
                Kind::Plain,
                Some(&page.focus[slots::PROMPT]),
                true,
                move |window, cx| {
                    settings.update(cx, |me, cx| {
                        me.open_prompt(profile, back.clone(), window, cx)
                    })
                },
            )
        });
        let remove = matches!(profile, Profile::Custom(_))
            .then(|| crate::settings::prompt::remove_profile_button(page, profile, cx));
        (view, remove)
    });
    div()
        .id(super::settings_id(&format!(
            "cleanup.card.{}.line",
            profile.key()
        )))
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::SM + space::XXS))
        .w_full()
        .min_w_0()
        .child(check)
        .child(
            ui::title(palette)
                .flex_none()
                .min_w(px(NAME))
                .max_w(px(2.0 * NAME))
                .child(name),
        )
        .child(small(cue).flex_1().min_w_0().truncate())
        .children(
            tuned
                .edited_for(target)
                .then(|| small("Edited".to_owned()).flex_none()),
        )
        .children(view)
        .children(remove)
        .into_any_element()
}

fn status_text(status: Option<AiStatus>, on: bool) -> String {
    match status {
        None => "No AI model is available.".into(),
        Some(AiStatus::NotDownloaded) if on => {
            "Not downloaded. Until it is ready, dictations get the basic cleanup only.".into()
        }
        Some(AiStatus::NotDownloaded) => "Downloads when you turn AI cleanup on.".into(),
        Some(AiStatus::Downloading(Some(percent))) => format!("Downloading {percent}%"),
        Some(AiStatus::Downloading(None)) => "Downloading".into(),
        Some(AiStatus::Verifying) => "Checking the download".into(),
        Some(AiStatus::Failed) => "The downloaded file is damaged. Download it again.".into(),
        Some(AiStatus::Preparing) => "Preparing the AI model".into(),
        Some(AiStatus::Ready) => "Ready".into(),
    }
}
