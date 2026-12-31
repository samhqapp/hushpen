//! Quick settings on Home: the settings people change most. Each row is the one its own page
//! draws, so a change here is the same change there.

use super::{Page, audio, cleanup, notice_of, open_devices, rows_of, settings_id};
use crate::dictation::Dictation;
use crate::motion;
use crate::settings::search::RowId;
use crate::settings::{Settings, slots};
use crate::theme::{self, Palette, radius, size, space};
use crate::ui::{self, Kind};
use crate::views::View;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Transformation, Window, canvas, div, px, radians, svg,
};
use hushpen_core::remote::ModelKind::Speech;
use std::cell::Cell;
use std::rc::Rc;

/// The last entry of the speech model menu, which opens Models. No model has this id.
const MORE: &str = "more";

/// One line that says what the next dictation uses. It opens in place on the controls. What needs
/// an answer shows under it, open or folded.
pub(crate) fn quick(
    settings: &Entity<Settings>,
    dictation: Option<&Entity<Dictation>>,
    cx: &mut App,
) -> AnyElement {
    let page = Page::new(settings, None, dictation, cx);
    let ai = settings.read(cx).stored_bool("cleanup.llm.enabled");
    let mut rows = rows_of(RowId::Language, &page, cx);
    // The language row leads; the notice about a language the model lacks stays in sight.
    let mut attention = rows.split_off(rows.len().min(1));
    rows.extend(speech_model(&page, cx));
    rows.push(cleanup::ai_cleanup(&page, cx));
    if ai {
        attention.extend(cleanup::ai_status(&page, cx));
    }
    rows.push(microphone(&page, cx));
    rows.push(audio::sounds(&page, cx));
    rows.push(audio::mute_output(&page, cx));
    if let Some(message) = settings.read(cx).notice.clone() {
        attention.push(notice_of(&page, "quick.notice", message));
    }
    Quick {
        palette: page.palette,
        summary: summary(&page, ai, cx).into(),
        rows,
        attention,
    }
    .into_any_element()
}

/// "Auto · TinyASR English · Default (Built-in Microphone) · AI cleanup".
fn summary(page: &Page, ai: bool, cx: &App) -> String {
    let me = page.settings.read(cx);
    let mut parts = Vec::new();
    if let Some(dictation) = &page.dictation {
        let language = dictation.read(cx).language(cx);
        parts.push(hushpen_core::language::label(&language).to_owned());
    }
    if me.ai.is_some() {
        parts.push(match me.speech_choices(cx) {
            Some(choices) if choices.ready.is_empty() => "No speech model".to_owned(),
            Some(choices) => choices
                .current
                .map_or_else(|| "No model chosen".to_owned(), |(_, name)| name),
            None if me.storage.settings.remote().route(Speech).ids().is_empty() => {
                "No speech device".to_owned()
            }
            None => "Speech model on a device".to_owned(),
        });
    }
    parts.push(me.mic.read(cx).saved_label());
    if ai {
        parts.push("AI cleanup".to_owned());
    }
    parts.join(" \u{b7} ")
}

/// Whether the card is open. It lasts while Home shows, so each visit starts folded.
struct Fold {
    open: bool,
    toggles: u8,
    focus: FocusHandle,
    /// The height of the controls as last laid out: notices and platforms change it.
    height: Rc<Cell<Pixels>>,
}

#[derive(IntoElement)]
struct Quick {
    palette: Palette,
    summary: SharedString,
    rows: Vec<AnyElement>,
    attention: Vec<AnyElement>,
}

impl RenderOnce for Quick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const TITLE: &str = "Quick settings";
        let palette = self.palette;
        let fold = window.use_keyed_state(settings_id("quick.fold"), cx, |_, cx| Fold {
            open: false,
            toggles: 0,
            focus: cx.focus_handle().tab_stop(true),
            height: Rc::default(),
        });
        let (open, focus, height, duration) = {
            let fold = fold.read(cx);
            let duration = if fold.toggles > 2 {
                motion::FAST
            } else {
                motion::BASE
            };
            (
                fold.open,
                fold.focus.clone(),
                Rc::clone(&fold.height),
                duration,
            )
        };
        let at = motion::toward(
            settings_id("quick.motion"),
            f32::from(open),
            duration,
            window,
            cx,
        );
        let shows_rows = open || at > 0.0;
        // The fill under the pointer follows the inside of the card's border.
        let corner = px(radius::nested(
            radius::GROUP,
            space::HAIRLINE,
            0.0,
            radius::BUTTON,
        ));
        let title = ui::title(palette)
            .id(settings_id("quick.heading"))
            .test_support()
            .role(Role::Heading)
            .aria_label(TITLE)
            .child(TITLE);
        let summary = ui::secondary(palette)
            .id(settings_id("quick.summary"))
            .test_support()
            .aria_label(self.summary.clone())
            .child(self.summary.clone());
        let (over, follow) = motion::hover(&settings_id("quick.toggle"), window, cx);
        let header = ui::row(palette)
            .id(settings_id("quick.toggle"))
            .test_support()
            .role(Role::Button)
            .aria_label(TITLE)
            .aria_expanded(open)
            .track_focus(&focus)
            .py(px(space::SM))
            .rounded_t(corner)
            .cursor_pointer()
            .bg(theme::faded(palette.hover(), over))
            .on_hover(follow)
            .active(move |style| style.bg(palette.hover()))
            .focus_visible(move |style| style.bg(palette.hover()))
            .on_click(move |_, _, cx| {
                fold.update(cx, |fold, cx| {
                    fold.open = !fold.open;
                    fold.toggles = fold.toggles.saturating_add(1);
                    cx.notify();
                })
            })
            .child(
                ui::text_column()
                    .child(title)
                    .child(ui::tooltip_if_cut(summary, self.summary)),
            )
            .child(
                svg()
                    .path(IconName::ChevronRight.path())
                    .with_transformation(Transformation::rotate(radians(
                        at * std::f32::consts::FRAC_PI_2,
                    )))
                    .size(px(size::QUIET_ICON))
                    .flex_none()
                    .text_color(palette.label_secondary),
            );
        let header = if shows_rows || !self.attention.is_empty() {
            header
        } else {
            header.rounded_b(corner)
        };
        let mut card = ui::group_frame(settings_id("quick"), palette).child(header);
        for row in self.attention {
            card = card.child(ui::line(palette)).child(row);
        }
        if !shows_rows {
            return card;
        }
        let measured = Rc::clone(&height);
        let mut controls = div().relative().flex().flex_col().flex_none().w_full();
        for row in self.rows {
            controls = controls.child(ui::line(palette)).child(row);
        }
        let controls = controls.child(
            canvas(
                move |bounds, _, _| measured.set(bounds.size.height),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        if at >= 1.0 {
            return card.child(controls);
        }
        // The first frame lays the controls out at no height, which measures them.
        card.child(
            div()
                .w_full()
                .flex_none()
                .h(height.get() * at)
                .overflow_hidden()
                .opacity(at)
                .child(controls),
        )
    }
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
