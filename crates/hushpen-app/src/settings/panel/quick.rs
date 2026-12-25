//! Quick settings on Home: the settings people change most. Each row is the one its own page
//! draws, so a change here is the same change there.

use super::{Page, audio, cleanup, notice_of, open_devices, rows_of, settings_id};
use crate::dictation::Dictation;
use crate::settings::search::RowId;
use crate::settings::{Settings, slots};
use crate::theme::{size, space};
use crate::ui::{self, Kind};
use crate::views::View;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    div, px,
};
use hushpen_core::remote::ModelKind::Speech;

/// The last entry of the speech model menu, which opens Models. No model has this id.
const MORE: &str = "more";

pub(crate) fn quick(
    settings: &Entity<Settings>,
    dictation: Option<&Entity<Dictation>>,
    cx: &mut App,
) -> AnyElement {
    let page = Page::new(settings, None, dictation, cx);
    let mut rows = rows_of(RowId::Language, &page, cx);
    rows.extend(speech_model(&page, cx));
    rows.push(cleanup::ai_cleanup(&page, cx));
    if settings.read(cx).stored_bool("cleanup.llm.enabled") {
        rows.extend(cleanup::ai_status(&page, cx));
    }
    rows.push(microphone(&page, cx));
    rows.push(audio::sounds(&page, cx));
    rows.push(audio::mute_output(&page, cx));
    if let Some(message) = settings.read(cx).notice.clone() {
        rows.push(notice_of(&page, "quick.notice", message));
    }
    const TITLE: &str = "Quick settings";
    // The type of Home's own Recent title, not the larger one of the Settings pages.
    let title = ui::secondary(page.palette)
        .id(settings_id("quick.heading"))
        .test_support()
        .role(Role::Heading)
        .aria_label(TITLE)
        .px(px(size::ROW_PADDING))
        .font_weight(FontWeight::SEMIBOLD)
        .child(TITLE);
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS + space::XXS))
        .w_full()
        .child(title)
        .child(ui::group(settings_id("quick"), page.palette, rows))
        .into_any_element()
}

/// The downloaded speech models of this computer, or the page to go to when there is no choice.
fn speech_model(page: &Page, cx: &mut App) -> Option<AnyElement> {
    const TITLE: &str = "Speech model";
    page.settings.read(cx).ai.as_ref()?;
    let Some(choices) = page.settings.read(cx).speech_choices(cx) else {
        let remote = page.settings.read(cx).storage.settings.remote();
        let detail = if remote.route(Speech).ids().is_empty() {
            "No device is set for speech"
        } else {
            "On the device or server set in Devices"
        };
        return Some(ui::labeled_row(
            page.palette,
            settings_id("quick.model.row"),
            TITLE,
            Some(detail.to_owned()),
            open_devices(page, "quick.devices", slots::QUICK_MODEL),
        ));
    };
    if choices.ready.is_empty() {
        let settings = page.settings.clone();
        return Some(ui::labeled_row(
            page.palette,
            settings_id("quick.model.row"),
            TITLE,
            Some("Download one before you dictate.".to_owned()),
            ui::button(
                page.palette,
                settings_id("quick.models"),
                "Open Models",
                Kind::Plain,
                Some(&page.focus[slots::QUICK_MODEL]),
                true,
                move |_, cx| settings.update(cx, |_, cx| cx.emit(View::Models)),
            ),
        ));
    }
    let (current, name) = choices
        .current
        .unwrap_or_else(|| (String::new(), "Choose a model".to_owned()));
    let menu = page.picker_open("quick.model", cx).then(|| {
        let options = choices
            .ready
            .into_iter()
            .map(|(id, name)| {
                let selected = id == current;
                (id, name, selected)
            })
            .chain([(MORE.to_owned(), "More in Models…".to_owned(), false)])
            .collect();
        page.options("quick.model", options, &page.options, |me, id, cx| {
            if id == MORE {
                me.close_picker(cx);
                cx.emit(View::Models);
            } else {
                me.set_speech_model(id, cx);
            }
        })
    });
    Some(page.menu(
        "quick.model",
        TITLE,
        "Turns what you say into text on this computer.",
        name,
        slots::QUICK_MODEL,
        menu,
    ))
}

fn microphone(page: &Page, cx: &mut App) -> AnyElement {
    let mic = page.settings.read(cx).mic.clone();
    let picker = crate::mic::panel::picker(&mic, true, cx);
    ui::labeled_row(
        page.palette,
        settings_id("quick.mic.row"),
        "Microphone",
        Some("The microphone Hushpen records from.".to_owned()),
        picker.into_any_element(),
    )
}
