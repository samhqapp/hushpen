//! Voice notes and calls: when a dictation becomes a note, and when a call is offered.

use super::Page;
use crate::meetings::{IGNORED_SETTING, MODE_SETTING};
use crate::settings::{Settings, slots};
use crate::ui;
use gpui_kit::{AnyElement, App};
use hushpen_core::meeting;

const DETECT: [(&str, &str); 4] = [
    ("off", "Off"),
    ("careful", "\u{201c}Take a note\u{201d}, then a pause"),
    ("balanced", "\u{201c}Take a note\u{201d}, no pause needed"),
    ("eager", "Also \u{201c}Remind me to\u{201d}"),
];

const MODES: [(&str, &str); 3] = [
    ("off", "Off"),
    ("ask", "Ask first"),
    ("auto", "Automatically"),
];

/// Wide enough for "Automatically".
const SEGMENT: f32 = 92.0;

/// The apps of the list. A call without a name has none to turn off.
const APPS: [(meeting::App, &str); 7] = [
    (meeting::App::Zoom, "Zoom"),
    (meeting::App::Teams, "Microsoft Teams"),
    (meeting::App::Meet, "Google Meet"),
    (meeting::App::Slack, "Slack"),
    (meeting::App::Discord, "Discord"),
    (meeting::App::Webex, "Webex"),
    (meeting::App::FaceTime, "FaceTime"),
];

fn label(choices: &[(&str, &'static str)], stored: &str, fallback: &'static str) -> String {
    let found = choices.iter().find(|(key, _)| *key == stored);
    found.map_or(fallback, |(_, label)| *label).to_owned()
}

fn options(choices: &[(&str, &str)], stored: &str) -> Vec<(String, String, bool)> {
    choices
        .iter()
        .map(|(key, label)| ((*key).to_owned(), (*label).to_owned(), *key == stored))
        .collect()
}

pub fn detect(page: &Page, cx: &mut App) -> AnyElement {
    let key = crate::controller::NOTES_SETTING;
    let stored = page.settings.read(cx).stored_str(key);
    let menu = page.picker_open(key, cx).then(|| {
        page.options(
            key,
            options(&DETECT, &stored),
            &page.options,
            Settings::set_note_detection,
        )
    });
    let detail = "Start a dictation with these words to save it as a note. The text is then not \
        typed.";
    page.menu(
        key,
        "Voice notes",
        detail,
        label(&DETECT, &stored, DETECT[1].1),
        slots::NOTES,
        menu,
    )
}

/// Wayland shows no window titles of other apps, so a call in a web page can go unnoticed.
fn calls_detail() -> &'static str {
    use hushpen_platform::keys::session::{Session, detect};
    if cfg!(target_os = "linux") && detect() == Session::Wayland {
        "When a call starts in an app such as Zoom. Wayland can hide a call in a browser. A \
         recording stops after 2 hours and is deleted within 7 days. The transcript stays."
    } else {
        "When a call starts in an app such as Zoom. A recording stops after 2 hours and is \
         deleted within 7 days. The transcript stays."
    }
}

pub fn meetings(page: &Page, cx: &mut App) -> AnyElement {
    const TITLE: &str = "Record calls";
    let stored = page.settings.read(cx).stored_str(MODE_SETTING);
    let known = MODES.iter().find(|(key, _)| *key == stored);
    let id = super::settings_id(MODE_SETTING);
    let settings = page.settings.clone();
    let control = ui::segmented(
        page.palette,
        id.clone(),
        TITLE,
        &MODES,
        SEGMENT,
        known.unwrap_or(&MODES[1]).0,
        &page.focus[slots::MEETINGS],
        move |key, _, cx| settings.update(cx, |me, cx| me.set_meetings(key, cx)),
    );
    page.stacked(format!("{id}.row").into(), TITLE, calls_detail(), control)
}

pub fn ignored(page: &Page, cx: &mut App) -> AnyElement {
    let stored = page.settings.read(cx).storage.settings.get(IGNORED_SETTING);
    let off = |app: meeting::App| {
        let on = stored
            .as_ref()
            .and_then(|map| map.get(app.key())?.as_bool());
        on == Some(true)
    };
    let named = APPS.into_iter().filter(|(app, _)| off(*app));
    let named: Vec<&str> = named.map(|(_, name)| name).collect();
    let value = match named.as_slice() {
        [] => "None".to_owned(),
        [one] => (*one).to_owned(),
        more => format!("{} apps", more.len()),
    };
    let menu = page.picker_open(IGNORED_SETTING, cx).then(|| {
        let choices = APPS
            .into_iter()
            .map(|(app, name)| (app.key().to_owned(), name.to_owned(), off(app)))
            .collect();
        page.options(
            IGNORED_SETTING,
            choices,
            &page.options,
            Settings::toggle_ignored_call,
        )
    });
    page.menu(
        IGNORED_SETTING,
        "Never record calls in",
        "Hushpen does not ask about calls in these apps.",
        value,
        slots::MEETINGS_IGNORED,
        menu,
    )
}
