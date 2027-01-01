//! Quick settings on Home: the settings people change most, one short row each. A row is the one
//! its own page draws, so a change here is the same change there.

use super::{Look, Page, audio, cleanup, notice_of, open_devices, rows_of, settings_id};
use crate::dictation::Dictation;
use crate::settings::search::RowId;
use crate::settings::{Settings, slots};
use crate::theme::size;
use crate::ui::{self, Kind, Notice};
use crate::views::View;
use gpui_kit::{AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, px};
use hushpen_core::remote::ModelKind::Speech;

/// The last entry of the speech model menu, which opens Models. No model has this id.
const MORE: &str = "more";

/// The room the widest name of a row with a menu takes, and the space after it.
const NAME_WIDTH: f32 = 98.0;

/// The card, `width` pixels wide. What needs an answer is in [`attention`].
pub(crate) fn quick(
    settings: &Entity<Settings>,
    dictation: Option<&Entity<Dictation>>,
    width: f32,
    cx: &mut App,
) -> AnyElement {
    let mut page = Page::new(settings, None, dictation, cx);
    page.look = Look::Quick;
    page.most = Some(width - 2.0 * size::ROW_PADDING - NAME_WIDTH);
    let rows = ui::same_width(page.most, || {
        let mut rows = rows_of(RowId::Language, &page, cx);
        // The notice about a language the model lacks is in `attention`.
        rows.truncate(1);
        rows.extend(speech_model(&page, cx));
        rows.push(cleanup::ai_cleanup(&page, cx));
        rows.push(microphone(&page, cx));
        rows.push(audio::sounds(&page, cx));
        rows.push(audio::mute_output(&page, cx));
        rows
    });
    let mut card = ui::group_frame(settings_id("quick"), page.palette)
        .pb(px(ui::CARD_END))
        .child(ui::card_head(
            page.palette,
            settings_id("quick.heading"),
            "Quick settings",
            "What Hushpen uses when you talk.",
            None,
        ));
    for row in rows {
        card = card.child(ui::line(page.palette)).child(row);
    }
    card.into_any_element()
}

/// The rows about these settings that ask for something: a language the model lacks, a cleanup
/// model that is not ready, a change that did not happen.
pub(crate) fn attention(
    settings: &Entity<Settings>,
    dictation: Option<&Entity<Dictation>>,
    cx: &mut App,
) -> Vec<AnyElement> {
    let page = Page::new(settings, None, dictation, cx);
    let mut rows: Vec<AnyElement> = rows_of(RowId::Language, &page, cx)
        .into_iter()
        .skip(1)
        .collect();
    let me = settings.read(cx);
    if me.ai.is_some()
        && me.speech_choices(cx).is_none()
        && me.storage.settings.remote().route(Speech).ids().is_empty()
    {
        // The card has the button that opens Devices.
        rows.push(ui::notice_row(
            page.palette,
            settings_id("quick.no-device"),
            "No device is set for speech. Choose one in Devices.".to_owned(),
            Notice::Alert,
            None,
        ));
    }
    if settings.read(cx).stored_bool("cleanup.llm.enabled") {
        rows.extend(cleanup::ai_status(&page, cx));
    }
    if let Some(message) = settings.read(cx).notice.clone() {
        rows.push(notice_of(&page, "quick.notice", message));
    }
    rows
}

/// The downloaded speech models of this computer, or the page to go to when there is no choice.
/// The notice of the dictation says what is missing.
pub(super) fn speech_model(page: &Page, cx: &mut App) -> Option<AnyElement> {
    const TITLE: &str = "Speech model";
    page.settings.read(cx).ai.as_ref()?;
    let row = |button: AnyElement| page.labeled(settings_id("quick.model.row"), TITLE, "", button);
    let Some(choices) = page.settings.read(cx).speech_choices(cx) else {
        return Some(row(open_devices(page, "quick.devices", slots::QUICK_MODEL)));
    };
    if choices.ready.is_empty() {
        let settings = page.settings.clone();
        let open = ui::button(
            page.palette,
            settings_id("quick.models"),
            "Open Models",
            Kind::Plain,
            Some(&page.focus[slots::QUICK_MODEL]),
            true,
            move |_, cx| settings.update(cx, |_, cx| cx.emit(View::Models)),
        );
        return Some(row(open.into_any_element()));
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
            .chain([(MORE.to_owned(), "More in Models".to_owned(), false)])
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
    Some(page.menu("quick.model", TITLE, "", name, slots::QUICK_MODEL, menu))
}

fn microphone(page: &Page, cx: &mut App) -> AnyElement {
    let mic = page.settings.read(cx).mic.clone();
    let picker = crate::mic::panel::picker_at_most(&mic, true, page.most, cx);
    page.labeled(settings_id("quick.mic.row"), "Microphone", "", picker)
}
