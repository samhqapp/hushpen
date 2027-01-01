//! The settings of reading aloud on Talk back. They are the rows of their own page in Settings, so
//! a row that is added there shows in both places by itself.

use super::{Look, Page, READING, rows_of};
use crate::read_aloud::panel::mix_row;
use crate::settings::search::{ROWS, RowId};
use crate::settings::{Section, Settings};
use crate::shortcuts::Shortcuts;
use crate::ui;
use gpui_kit::{AnyElement, App, Entity};

/// The settings Talk back shows in its own way, over the fold: the voices as a list, each with a
/// button that plays it, and the speed.
pub(crate) const ON_THE_PAGE: [RowId; 3] = [RowId::Voice, RowId::ReadSpeed, RowId::ReadPreview];

/// Every setting of reading aloud, in the order of Settings.
pub(crate) fn reading_rows() -> impl Iterator<Item = RowId> {
    ROWS.iter()
        .filter(|row| row.section == Section::Voice || row.id == RowId::ReadAloud)
        .map(|row| row.id)
}

/// The rows of every setting but [`ON_THE_PAGE`], and a way to hear mixed voices, for a card with
/// `width` pixels between its edges.
pub(crate) fn reading(
    settings: &Entity<Settings>,
    shortcuts: Option<&Entity<Shortcuts>>,
    width: f32,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut page = Page::new(settings, shortcuts, None, cx);
    page.look = Look::Short;
    page.wide = true;
    page.most = Some(width);
    page.stacked = true;
    ui::same_width(page.most, || {
        let mut rows: Vec<AnyElement> = reading_rows()
            .filter(|row| !ON_THE_PAGE.contains(row))
            .flat_map(|row| rows_of(row, &page, cx))
            .collect();
        if let Some(read) = settings.read(cx).read_aloud.clone() {
            rows.extend(mix_row(page.palette, &read, READING, cx));
        }
        rows
    })
}
