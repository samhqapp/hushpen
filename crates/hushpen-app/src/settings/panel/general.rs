//! App & updates: launch at login, start hidden, the size of the window, and the way to About.

use super::Page;
use crate::settings::{Place, Settings, slots};
use crate::theme::size;
use crate::ui;
use crate::views::View;
use crate::window_size::WindowSize;
use gpui_kit::{AnyElement, App};

pub fn window_size(page: &Page, cx: &mut App) -> AnyElement {
    let settings = page.settings.clone();
    let control = ui::segmented(
        page.palette,
        super::settings_id("general.windowSize"),
        "Window size",
        &WindowSize::ALL.map(|(_, key, label)| (key, label)),
        size::ROW_SEGMENT_WIDTH,
        WindowSize::now(cx).key(),
        &page.focus[slots::WINDOW_SIZE],
        move |key, _, cx| {
            let picked = WindowSize::ALL.iter().find(|(_, name, _)| *name == key);
            if let Some((choice, ..)) = picked {
                settings.update(cx, |me, cx| me.set_window_size(*choice, cx));
            }
        },
    );
    page.stacked(
        super::settings_id("general.windowSize.row"),
        "Window size",
        "Auto is 125%. The window is never larger than your screen.",
        control,
    )
}

pub fn launch_at_login(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).launch_at_login();
    page.toggle(
        "general.launchAtLogin",
        "Launch at login",
        "Hushpen starts when you log in.",
        on,
        slots::LOGIN,
        Settings::toggle_launch_at_login,
    )
}

pub fn start_hidden(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("startup.startHidden");
    page.toggle(
        "general.startHidden",
        "Start hidden",
        if cfg!(target_os = "macos") {
            "When Hushpen starts at login, it shows only its menu bar icon."
        } else {
            "When Hushpen starts at login, it shows only its tray icon."
        },
        on,
        slots::HIDDEN,
        Settings::toggle_start_hidden,
    )
}

/// The version, and the button that opens About.
pub fn about(page: &Page, cx: &App) -> AnyElement {
    let to = Place::View(View::About);
    let updater = page.settings.read(cx).updater.as_ref();
    let version = updater.map_or(hushpen_core::BUILD_VERSION, |up| {
        up.read(cx).current().as_str()
    });
    ui::labeled_row(
        page.palette,
        super::settings_id("app.about.row"),
        format!("Version {version}"),
        Some("Website, licenses and support.".to_owned()),
        super::open_button(page, "app.about", "Open", slots::ABOUT, to),
    )
}
