//! Dictation bar: whether it shows and whether it stays between dictations. Where it sits is set
//! on the small screen of [`super::screen`], and on General all of it is one choice.

use super::Page;
use crate::settings::{Settings, slots};
use crate::theme::size;
use crate::ui;
use gpui_kit::{AnyElement, App};

const PLACES: [(&str, &str); 3] = [("off", "Off"), ("bottom", "Bottom"), ("top", "Top")];

pub fn show(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("overlay.enabled");
    page.toggle(
        "flowbar.enabled",
        "Show the dictation bar",
        "The floating bar while you dictate.",
        on,
        slots::FLOWBAR,
        Settings::toggle_flow_bar,
    )
}

pub fn idle(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("overlay.idleVisible");
    page.toggle(
        "flowbar.idle",
        "Show between dictations",
        "The bar stays on screen between dictations.",
        on,
        slots::FLOWBAR_IDLE,
        Settings::toggle_flow_bar_idle,
    )
}

/// Off, Bottom or Top: the switch and the place in one control, for General.
pub fn place(page: &Page, cx: &mut App) -> AnyElement {
    const TITLE: &str = "Dictation bar";
    let me = page.settings.read(cx);
    let (shown, position) = (
        me.stored_bool("overlay.enabled"),
        me.stored_str("overlay.position"),
    );
    let chosen = match (shown, position.as_str()) {
        (false, _) => "off",
        (true, "top") => "top",
        (true, _) => "bottom",
    };
    let settings = page.settings.clone();
    let control = ui::segmented(
        page.palette,
        super::settings_id("general.bar"),
        TITLE,
        &PLACES,
        size::ROW_SEGMENT_WIDTH,
        chosen,
        &page.focus[slots::BAR],
        move |key, _, cx| {
            settings.update(cx, |me, cx| {
                if shown == (key == "off") {
                    me.toggle_flow_bar(cx);
                }
                if key != "off" {
                    me.set_position(key, cx);
                }
            })
        },
    );
    page.labeled(super::settings_id("general.bar.row"), TITLE, "", control)
}
