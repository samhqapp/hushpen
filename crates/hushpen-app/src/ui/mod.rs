//! The native building blocks the views share: the grouped section and the lines between its
//! rows ([`group`]), the rows ([`rows`]), the controls ([`controls`]), the pop-up buttons
//! and their menus ([`menu`]), and the tooltips ([`tooltip`]). Colors come from the
//! [`Palette`] the view passes in.

mod announced;
mod controls;
mod fade;
mod group;
mod hover;
mod list;
mod menu;
#[cfg(test)]
mod menu_tests;
mod pinned;
mod rows;
mod scope;
mod sheet;
mod tooltip;
mod waiting;

pub(crate) use announced::announced;
#[cfg(test)]
pub(crate) use controls::switch_frame;
pub use controls::{
    Kind, Slider, back_button, back_to, button, faint_button, field, icon_button,
    icon_button_enabled, quiet_icon_button, search_field, segmented, swap_icon, swap_icon_button,
    switch, track, track_in, wide_button, wide_segmented, wide_slider,
};
pub use fade::{FADE_DEPTH, card_fade, edge_fade, scroll_handle};
pub use group::{
    CARD_END, advanced, card, card_head, columns, edged, fold, group, group_frame, heading, line,
    section, titled_section,
};
pub use hover::{ROW_REACH, hover_fill, row_fill};
pub use list::{ListRow, list};
pub use menu::{Menu, PopUp, pop_up};
pub use pinned::pinned;
pub use rows::{
    Notice, card_row, fact_row, field_row, help_text, icon_row, labeled_row, menu_row, meter_row,
    named_lines, notice_row, one_choice_row, press_row, row, short_row, slider_row,
    slider_with_reading, stacked_row, toggle_row,
};
pub use scope::{own_width, roomy, same_width, short_sliders};
pub use sheet::{Sheet, sheet, sheet_leaving};
pub use tooltip::{covered, tooltip, tooltip_if_cut};
pub use waiting::waiting;

use crate::theme::{BODY, Palette, SECONDARY, StyledType, size, space};
use gpui_kit::assets::IconName;
use gpui_kit::{Div, IntoElement, Styled, div, px, svg};

/// Space between the icon of a row and its text.
pub const ROW_GAP: f32 = space::SM;

/// The monochrome icon at the start of a row.
pub fn icon(palette: Palette, name: IconName) -> impl IntoElement {
    svg()
        .path(name.path())
        .size(px(size::NAV_ICON))
        .flex_none()
        .text_color(palette.label_secondary)
}

/// A small monochrome glyph at the end of a row or inside a button.
pub fn glyph(palette: Palette, name: IconName) -> impl IntoElement {
    svg()
        .path(name.path())
        .size(px(size::GLYPH))
        .flex_none()
        .text_color(palette.label_secondary)
}

/// The icon buttons of a row, in a group as wide as `slots` buttons with `gap` between them. A
/// row with fewer buttons leaves no hole between them. They start at the left; chain
/// `justify_end` to pack them against the right end instead.
pub fn icon_group(slots: usize, gap: f32) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(gap))
        .w(px(icon_group_width(slots, gap)))
}

/// The width of `slots` icon buttons with `gap` between them.
pub fn icon_group_width(slots: usize, gap: f32) -> f32 {
    let slots = slots as f32;
    slots * size::BUTTON_HEIGHT + (slots - 1.0) * gap
}

/// The text of a row, which takes the room the controls leave.
pub fn text_column() -> Div {
    div().flex_1().min_w_0().flex().flex_col()
}

/// A row title: one line, cut with an ellipsis.
pub fn title(palette: Palette) -> Div {
    div().text_token(BODY).text_color(palette.label).truncate()
}

/// The short line under a title, or a group footer: one line, cut with an ellipsis.
pub fn secondary(palette: Palette) -> Div {
    div()
        .text_token(SECONDARY)
        .text_color(palette.label_secondary)
        .truncate()
}

/// A status word or value at the right end of a row. It never wraps.
pub fn value(palette: Palette) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_token(BODY)
        .text_color(palette.label_secondary)
}
