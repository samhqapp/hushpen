//! Audio: the microphone, its boost, and its enhance, the cue sounds and their volume, and the longest a
//! dictation runs.

use super::Page;
use crate::enhance::Mode;
use crate::settings::{Settings, slots};
use crate::theme::space;
use crate::ui::{self, Kind};
use gpui_kit::{AnyElement, App, ParentElement as _, Styled as _, Window, div, px};

/// The lengths offered for a dictation, in minutes, inside the range the store accepts.
const MINUTE_CHOICES: [i64; 10] = [2, 4, 6, 10, 15, 30, 60, 120, 180, 240];

/// Leaves room for the title beside the Adjust button of Custom.
const ENHANCE_SEGMENT: f32 = 64.0;

/// The boost slider runs from 100% at the left end to 200% at the right.
pub fn input_gain(page: &Page, cx: &mut App) -> AnyElement {
    let gain = page
        .settings
        .read(cx)
        .stored_f64(crate::mic::GAIN_SETTING)
        .unwrap_or(1.5) as f32;
    let settings = page.settings.clone();
    slider(
        page,
        "For a quiet microphone",
        ui::Slider {
            id: super::settings_id(crate::mic::GAIN_SETTING),
            label: "Microphone boost",
            position: gain - 1.0,
            reading: percent(gain),
            focus: &page.focus[slots::INPUT_GAIN],
        },
        move |position, cx| settings.update(cx, |me, cx| me.set_input_gain(1.0 + position, cx)),
    )
}

fn slider(
    page: &Page,
    detail: &str,
    control: ui::Slider,
    set: impl Fn(f32, &mut App) + 'static,
) -> AnyElement {
    let (id, title) = (control.id.clone(), control.label);
    let control = ui::slider_with_reading(page.palette, control, set);
    page.labeled(format!("{id}.row").into(), title, detail, control)
}

/// Off, Auto, or Custom, and with Custom the Adjust button that opens the tuning sheet.
pub fn enhance(page: &Page, cx: &mut App) -> AnyElement {
    let mode = crate::enhance::mode(&page.settings.read(cx).storage);
    let choices: Vec<_> = Mode::ALL
        .into_iter()
        .map(|mode| (mode.key(), mode.label()))
        .collect();
    let choose = {
        let settings = page.settings.clone();
        move |key: &'static str, window: &mut Window, cx: &mut App| {
            if let Some(mode) = Mode::from_key(key) {
                settings.update(cx, |me, cx| me.set_enhance_mode(mode, window, cx));
            }
        }
    };
    let adjust = (mode == Mode::Custom).then(|| {
        let settings = page.settings.clone();
        let back = page.focus[slots::ENHANCE_ADJUST].clone();
        // It stands beside the three choices, where the width of the menus has no room.
        ui::own_width(|| {
            ui::button(
                page.palette,
                super::settings_id("audio.enhance.adjust"),
                "Adjust",
                Kind::Plain,
                Some(&page.focus[slots::ENHANCE_ADJUST]),
                true,
                move |window, cx| {
                    settings.update(cx, |me, cx| me.open_tuning(back.clone(), window, cx))
                },
            )
        })
    });
    let trailing = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(ui::segmented(
            page.palette,
            super::settings_id("audio.enhance"),
            "Clearer speech",
            &choices,
            ENHANCE_SEGMENT,
            mode.key(),
            &page.focus[slots::ENHANCE],
            choose,
        ))
        .children(adjust);
    // With Custom the Adjust button takes the room of the help.
    let detail = if mode == Mode::Custom {
        ""
    } else {
        "Helps the model hear you"
    };
    page.labeled(
        super::settings_id("audio.enhance.row"),
        "Clearer speech",
        detail,
        trailing,
    )
}

pub fn sounds(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("audio.cueSounds");
    page.toggle(
        "audio.sounds",
        "Sounds",
        "At the start and at the end",
        on,
        slots::SOUNDS,
        Settings::toggle_sounds,
    )
}

pub fn mute_output(page: &Page, cx: &mut App) -> AnyElement {
    // A picture test shows one text, so the saved pictures do not depend on the machine's tools.
    let available = cfg!(feature = "pixel-tests") || hushpen_audio::output_mute::available();
    let detail = if available {
        "Comes back when you finish"
    } else {
        "Install wpctl or pactl first"
    };
    let on = page
        .settings
        .read(cx)
        .stored_bool("audio.muteWhileDictating");
    let id = super::settings_id("audio.muteWhileDictating");
    let title = "Mute other audio while dictating";
    let settings = page.settings.clone();
    page.labeled(
        format!("{id}.row").into(),
        title,
        detail,
        ui::switch(
            page.palette,
            id,
            title,
            on,
            available || on,
            &page.focus[slots::MUTE_OUTPUT],
            move |_, cx| settings.update(cx, |me, cx| me.toggle_output_mute(cx)),
        ),
    )
}

pub fn cue_volume(page: &Page, cx: &mut App) -> AnyElement {
    let volume = page
        .settings
        .read(cx)
        .stored_f64("audio.cueVolume")
        .unwrap_or(0.05);
    let settings = page.settings.clone();
    let volume = volume as f32;
    slider(
        page,
        "",
        ui::Slider {
            id: super::settings_id("audio.cueVolume"),
            label: "Sound volume",
            position: volume,
            reading: fine_percent(volume),
            focus: &page.focus[slots::CUE_VOLUME],
        },
        move |volume, cx| settings.update(cx, |me, cx| me.set_cue_volume(volume, cx)),
    )
}

/// `1.5` reads `150%`.
fn percent(fraction: f32) -> String {
    format!("{:.0}%", fraction * 100.0)
}

/// Like [`percent`] in steps of 2.5%: `0.125` reads `12.5%`, `0.15` reads `15%`.
fn fine_percent(fraction: f32) -> String {
    format!("{}%", (fraction * 1000.0).round() / 10.0)
}

pub fn max_length(page: &Page, cx: &mut App) -> AnyElement {
    let stored = page
        .settings
        .read(cx)
        .stored_f64("dictation.maxMinutes")
        .map_or(6, |minutes| minutes as i64);
    let range = hushpen_store::settings::range("dictation.maxMinutes");
    let mut minutes: Vec<i64> = MINUTE_CHOICES
        .into_iter()
        .chain([stored])
        .filter(|choice| {
            range
                .as_ref()
                .is_some_and(|range| range.contains(&(*choice as f64)))
        })
        .collect();
    minutes.sort_unstable();
    minutes.dedup();
    minutes.push(0);
    let menu = page.picker_open("audio.maxMinutes", cx).then(|| {
        let choices = minutes
            .into_iter()
            .map(|choice| (choice.to_string(), minutes_label(choice), choice == stored))
            .collect();
        page.options(
            "audio.maxMinutes",
            choices,
            &page.options,
            |me, value, cx| {
                if let Ok(minutes) = value.parse() {
                    me.set_max_minutes(minutes, cx);
                }
            },
        )
    });
    page.menu(
        "audio.maxMinutes",
        "Maximum length",
        if stored == 0 {
            "Until you stop it"
        } else {
            "Then the dictation stops"
        },
        minutes_label(stored),
        slots::MAX_MINUTES,
        menu,
    )
}

fn minutes_label(minutes: i64) -> String {
    match minutes {
        0 => "Never".into(),
        60 => "1 hour".into(),
        120 | 180 | 240 => format!("{} hours", minutes / 60),
        _ => format!("{minutes} minutes"),
    }
}
