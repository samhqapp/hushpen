//! General: launch at login, start hidden, and the menu bar icon.

use super::Page;
use crate::settings::{Settings, slots};
use gpui_kit::{AnyElement, App};
use hushpen_core::os::Os;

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
        "A start at login shows only the tray icon.",
        on,
        slots::HIDDEN,
        Settings::toggle_start_hidden,
    )
}

/// The `menubar.icon` values and their labels, in menu order. The values are the store's list.
const MENU_BAR_ICONS: [(&str, &str); 4] = [
    ("soft", "Softer square"),
    ("solid", "Solid square"),
    ("lady", "Lady only"),
    ("classic", "Classic with pen"),
];

/// Which glyph the macOS menu bar shows. Linux panels keep their own glyph, so the row is macOS
/// only.
pub fn menu_bar_icon(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    if Os::current() != Os::Mac {
        return Vec::new();
    }
    let icon = page.settings.read(cx).stored_str("menubar.icon");
    let current = MENU_BAR_ICONS
        .iter()
        .find(|(key, _)| *key == icon)
        .map_or(MENU_BAR_ICONS[0].1, |(_, label)| *label);
    let menu = page.picker_open("general.menuBarIcon", cx).then(|| {
        let choices = MENU_BAR_ICONS
            .into_iter()
            .map(|(value, text)| (value.to_owned(), text.to_owned(), icon == value))
            .collect();
        page.options(
            "general.menuBarIcon",
            choices,
            &page.options,
            Settings::set_menu_bar_icon,
        )
    });
    vec![page.menu(
        "general.menuBarIcon",
        "Menu bar icon",
        "The Hushpen icon in the menu bar.",
        current.to_owned(),
        slots::MENU_BAR_ICON,
        menu,
    )]
}
