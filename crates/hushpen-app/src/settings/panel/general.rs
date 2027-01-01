//! General: launch at login, start hidden, and the size of the window.

use super::Page;
use crate::settings::{Settings, slots};
use crate::theme::size;
use crate::ui;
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
    ui::labeled_row(
        page.palette,
        super::settings_id("general.windowSize.row"),
        "Window size",
        Some("Auto is 125%, or what fits on your screen.".to_owned()),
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
