//! The Microphone row of Settings > Audio: the microphone pop-up and the test button in one row,
//! the level meter while a test runs, and the notice. The controls keep their `home.mic.*` hook
//! ids, which the harness scripts use.

use super::{CaptureState, CaptureUse, Mic};
use crate::hook;
use crate::theme::{self, Palette, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, IntoElement as _, ParentElement, Styled, Window, div, px,
};
use hushpen_audio::DEFAULT_ID;

struct Snapshot {
    /// A test is listening, so the meter shows.
    testing: bool,
    /// A dictation owns the stream, so the test button rests.
    busy: bool,
    meter: Vec<f32>,
    notice: Option<String>,
    current: String,
    choices: Vec<(String, String, bool)>,
    picker_open: bool,
    button_focus: FocusHandle,
    picker_focus: FocusHandle,
    row_focus: Vec<FocusHandle>,
}

/// The lines of the row, for the Audio group: `settings.audio.mic`, then the meter and the
/// notice when they show. `button` is the way out the notice offers; a start that failed offers
/// Try Again.
pub fn rows(mic: &Entity<Mic>, button: Option<AnyElement>, cx: &mut App) -> Vec<AnyElement> {
    let view = snapshot(mic, cx);
    let palette = theme::palette(cx);
    let button = button.or_else(|| {
        let (retry, focus) = {
            let mic = mic.read(cx);
            (mic.can_retry(), mic.retry_focus.clone())
        };
        let mic = mic.clone();
        retry.then(|| {
            ui::button(
                palette,
                hook::id("home", "mic.retry"),
                "Try Again",
                Kind::Plain,
                Some(&focus),
                true,
                move |_, cx| {
                    let _ = mic.update(cx, |mic, cx| mic.start(CaptureUse::Test, cx));
                },
            )
            .into_any_element()
        })
    });
    let mut rows = vec![header(palette, mic, &view)];
    if view.testing {
        rows.push(ui::meter_row(palette, "home", &view.meter, true));
    }
    if let Some(message) = view.notice {
        rows.push(ui::notice_row(
            palette,
            hook::id("home", "mic.notice"),
            message,
            Notice::Alert,
            button,
        ));
    }
    rows
}

fn snapshot(mic: &Entity<Mic>, cx: &App) -> Snapshot {
    let mic = mic.read(cx);
    let listening = mic.state() == CaptureState::Listening;
    let busy = listening && mic.session_use() == Some(CaptureUse::Dictation);
    Snapshot {
        testing: listening && !busy,
        busy,
        meter: mic.meter(),
        notice: mic.notice().map(|notice| notice.message.clone()),
        current: mic.saved_label(),
        choices: mic.choices(),
        picker_open: mic.picker_open,
        button_focus: mic.button_focus.clone(),
        picker_focus: mic.picker_focus.clone(),
        row_focus: mic.row_focus.clone(),
    }
}

/// The microphone pop-up alone, for the setup.
pub fn picker(mic: &Entity<Mic>, enabled: bool, cx: &mut App) -> AnyElement {
    picker_at_most(mic, enabled, None, cx)
}

/// The same, at most `most` pixels wide.
pub fn picker_at_most(
    mic: &Entity<Mic>,
    enabled: bool,
    most: Option<f32>,
    cx: &mut App,
) -> AnyElement {
    let view = snapshot(mic, cx);
    pop_up(theme::palette(cx), mic, &view, enabled, most)
}

fn pop_up(
    palette: Palette,
    mic: &Entity<Mic>,
    view: &Snapshot,
    enabled: bool,
    most: Option<f32>,
) -> AnyElement {
    let toggle = {
        let mic = mic.clone();
        move |_: &mut Window, cx: &mut App| {
            mic.update(cx, |mic, cx| {
                mic.picker_open = !mic.picker_open;
                cx.notify();
            });
        }
    };
    ui::pop_up(
        palette,
        ui::PopUp {
            id: hook::id("home", "mic.picker"),
            label: "Microphone",
            current: view.current.clone(),
            enabled,
            focus: &view.picker_focus,
            menu: view.picker_open.then(|| menu(mic, view)),
        }
        .at_most(most),
        toggle,
    )
}

fn header(palette: Palette, mic: &Entity<Mic>, view: &Snapshot) -> AnyElement {
    let test = {
        let mic = mic.clone();
        move |_: &mut Window, cx: &mut App| {
            mic.update(cx, |mic, cx| {
                if mic.state() == CaptureState::Listening {
                    let _ = mic.stop(cfg!(feature = "test-automation"), cx);
                } else {
                    let _ = mic.start(CaptureUse::Test, cx);
                }
            });
        }
    };
    let detail = if view.busy {
        "Mic in use by dictation"
    } else if view.testing {
        "Listening"
    } else {
        "The microphone Hushpen records from."
    };
    let label = if view.testing { "Stop test" } else { "Test" };
    ui::labeled_row(
        palette,
        hook::id("settings", "audio.mic"),
        "Microphone",
        Some(detail.to_owned()),
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(pop_up(palette, mic, view, true, None))
            .child(ui::button(
                palette,
                hook::id("home", "mic.record"),
                label,
                Kind::Plain,
                (!view.busy).then_some(&view.button_focus),
                !view.busy,
                test,
            )),
    )
}

/// The open menu: Default under `home.mic.device.default`, then each microphone under
/// `home.mic.device.<n>` from 1.
fn menu(mic: &Entity<Mic>, view: &Snapshot) -> ui::Menu {
    let close = mic.clone();
    let menu = ui::Menu::new(hook::id("home", "mic.list"), move |cx| {
        close.update(cx, |mic, cx| {
            mic.picker_open = false;
            cx.notify();
        })
    });
    view.choices.iter().zip(&view.row_focus).enumerate().fold(
        menu,
        |menu, (index, ((id, label, chosen), focus))| {
            let choose = {
                let (mic, id) = (mic.clone(), id.clone());
                move |_: &mut Window, cx: &mut App| {
                    mic.update(cx, |mic, cx| {
                        let _ = mic.select(&id, cx);
                    });
                }
            };
            let element_id = if id == DEFAULT_ID {
                hook::id("home", "mic.device.default")
            } else {
                hook::indexed("home", "mic.device", index)
            };
            menu.option(element_id, label.clone(), None, *chosen, focus, choose)
        },
    )
}
