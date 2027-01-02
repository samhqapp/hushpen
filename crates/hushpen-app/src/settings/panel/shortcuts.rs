//! Shortcuts: the recorder rows the Shortcuts view draws. Without that view there is nothing to
//! show.

use super::{Look, Page};
use crate::shortcuts::panel;
use crate::theme::size;
use gpui_kit::{AnyElement, App};
use hushpen_core::shortcut::Slot;

/// The recorder field in a card of two columns, so the name of the shortcut keeps its room and
/// "Right Option+Right Shift" still fits on one line.
const COLUMN_FIELD: f32 = 160.0;

pub fn keys_off(page: &Page, cx: &mut App) -> Option<AnyElement> {
    let shortcuts = page.shortcuts.as_ref()?;
    let message = shortcuts.read(cx).why_off()?.to_owned();
    let button = super::open_permissions(page, "shortcut.permissions", &message);
    panel::keys_off_row(shortcuts, button, cx)
}

pub fn slot(page: &Page, slot: Slot, cx: &mut App) -> Vec<AnyElement> {
    let look = panel::Look {
        field: if page.wide {
            COLUMN_FIELD
        } else {
            size::FIELD_WIDTH
        },
        help: page.look == Look::Full,
        narrow: page.wide,
        stacked: page.stacked,
    };
    page.shortcuts.as_ref().map_or_else(Vec::new, |shortcuts| {
        panel::slot_rows(shortcuts, slot, look, cx)
    })
}
