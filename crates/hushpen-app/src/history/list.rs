//! The list of the History view: the page reads, the search, and the rows that are drawn.

use super::{History, PAGE, ROW_HEIGHT, Strip, day};
use crate::hook;
use gpui_kit::{Context, FocusHandle, Point, Window, px};
use hushpen_store::history::{self, Row};
use hushpen_store::meeting;
use hushpen_store::suggestion;
use std::collections::HashMap;
use std::ops::Range;
use std::time::Instant;

/// The height of one suggestion strip under a row: its line, and its buttons.
pub const STRIP_HEIGHT: f32 = 80.0;
/// The height of the day above its first row.
pub const HEADING_HEIGHT: f32 = 28.0;

/// What the user said to a suggestion strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Add,
    Never,
    Hide,
}

impl Answer {
    fn key(self) -> &'static str {
        match self {
            Answer::Add => "suggestion add",
            Answer::Never => "suggestion never",
            Answer::Hide => "suggestion hide",
        }
    }
}

/// Rows kept ready above and below the screen.
const BUFFER: usize = 3;
/// How close to the end of the list, in pixels, the next page is asked for.
const NEXT_PAGE_REACH: f32 = 160.0;
const FALLBACK_VIEWPORT: f32 = 486.0;

impl History {
    fn scrolled(&self) -> f32 {
        f32::from(-self.scroll.offset().y).max(0.0)
    }

    fn viewport(&self) -> f32 {
        match f32::from(self.scroll.bounds().size.height) {
            height if height > 0.0 => height,
            _ => FALLBACK_VIEWPORT,
        }
    }

    /// The rows that are drawn: the ones on the screen and a few around them. A list of
    /// hundreds of rows would take a whole frame to lay out.
    pub fn window_rows(&self) -> Range<usize> {
        let scrolled = self.scrolled();
        let first = self.row_at(scrolled);
        let end = (self.row_at(scrolled + self.viewport()) + 1 + BUFFER).min(self.rows.len());
        first.saturating_sub(BUFFER).min(end)..end
    }

    /// The index of the row at `y` below the top of the list.
    fn row_at(&self, y: f32) -> usize {
        let mut bottom = 0.0;
        for index in 0..self.rows.len() {
            bottom += self.row_height(index);
            if bottom > y {
                return index;
            }
        }
        self.rows.len()
    }

    /// The row at `index` is the first of its day, so the day stands above it.
    pub fn has_heading(&self, index: usize) -> bool {
        self.headings.get(index).copied().unwrap_or(false)
    }

    /// Finds the first row of each day among the loaded rows.
    fn find_headings(&mut self) {
        let mut last = None;
        self.headings.clear();
        for row in &self.rows {
            let day = day::of(row.created_at);
            self.headings.push(last != Some(day));
            last = Some(day);
        }
    }

    /// The open suggestions under a row.
    pub fn strips(&self, id: &str) -> &[Strip] {
        self.suggestions.get(id).map_or(&[], Vec::as_slice)
    }

    /// A row with the day above it and the suggestion strips under it.
    fn row_height(&self, index: usize) -> f32 {
        let heading = if self.has_heading(index) {
            HEADING_HEIGHT
        } else {
            0.0
        };
        let strips = if self.suggestions.is_empty() {
            0
        } else {
            self.strips(&self.rows[index].id).len()
        };
        heading + ROW_HEIGHT + strips as f32 * STRIP_HEIGHT
    }

    /// The height of these rows with all that belongs to them, for the space that stands in for
    /// them.
    pub fn rows_height(&self, rows: Range<usize>) -> f32 {
        rows.map(|index| self.row_height(index)).sum()
    }

    /// Reads the open suggestions again. Focus handles of suggestions that stay are kept.
    fn load_suggestions(&mut self, cx: &mut Context<Self>) {
        let open = suggestion::open(&self.storage.database).unwrap_or_else(|error| {
            log::warn!("the suggestions could not be read: {error}");
            Vec::new()
        });
        let mut old: HashMap<i64, [FocusHandle; 3]> = self
            .suggestions
            .drain()
            .flat_map(|(_, strips)| strips)
            .map(|strip| (strip.suggestion.id, strip.focus))
            .collect();
        for suggestion in open {
            let focus = old
                .remove(&suggestion.id)
                .unwrap_or_else(|| std::array::from_fn(|_| cx.focus_handle().tab_stop(true)));
            self.suggestions
                .entry(suggestion.transcript_id.clone())
                .or_default()
                .push(Strip { suggestion, focus });
        }
    }

    /// Add, Never, or ✕ on a suggestion strip.
    pub fn answer_suggestion(&mut self, id: i64, answer: Answer, cx: &mut Context<Self>) {
        let done = self.controller.update(cx, |controller, cx| match answer {
            Answer::Add => controller.add_suggestion(id, cx),
            Answer::Never => controller.dismiss_suggestion(id, true, cx),
            Answer::Hide => controller.dismiss_suggestion(id, false, cx),
        });
        hook::record_event("history", answer.key());
        self.message = done.err();
        cx.notify();
    }

    /// True when the end of the loaded rows is on the screen and there are more to load. The
    /// scroll range is the one of the last painted frame, so a page that was just asked for
    /// is not asked for again until the range has grown.
    pub fn page_due(&self) -> bool {
        let max = f32::from(self.scroll.max_offset().y);
        let due = self.next.is_some()
            && max > 0.0
            && self.scrolled() > 0.0
            && self.scrolled() >= max - NEXT_PAGE_REACH
            && (max - self.asked_at.get()).abs() > 1.0;
        if due {
            self.asked_at.set(max);
        }
        due
    }

    /// Scrolls so that the row shows, and gives its focus handle.
    pub fn reveal_row(&self, index: usize) -> Option<FocusHandle> {
        let handle = self.row_focus.get(index)?.clone();
        let top = self.rows_height(0..index);
        let bottom = top + self.row_height(index);
        let (scrolled, viewport) = (self.scrolled(), self.viewport());
        let target = if top < scrolled {
            Some(top - ROW_HEIGHT / 2.0)
        } else if bottom > scrolled + viewport {
            Some(bottom - viewport + ROW_HEIGHT / 2.0)
        } else {
            None
        };
        if let Some(target) = target {
            let offset = self.scroll.offset();
            self.scroll
                .set_offset(Point::new(offset.x, px(-target.max(0.0))));
        }
        Some(handle)
    }

    /// Merge links to saved meetings into the same (time, id) cursor as
    /// dictations. Keep the transcript in Notes, including on Clear history.
    fn page(
        &self,
        after: Option<&history::Cursor>,
        limit: usize,
    ) -> hushpen_store::Result<history::Page> {
        let db = &self.storage.database;
        let mut page = history::page(db, &self.query, after, limit)?;
        let meetings = meeting::search(db, &self.query)?;
        page.rows.extend(
            meetings
                .into_iter()
                .filter(|m| {
                    m.state == meeting::State::Ready
                        && after.is_none_or(|cursor| {
                            (m.started_at, &m.id) < (cursor.created_at, &cursor.id)
                        })
                })
                .take(limit + 1)
                .map(|m| Row {
                    id: m.id,
                    created_at: m.started_at,
                    kind: "meeting".into(),
                    status: "completed".into(),
                    duration_ms: m.duration_ms,
                    final_text: Some(m.title),
                    ..Row::default()
                }),
        );
        page.rows
            .sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
        if page.rows.len() > limit {
            page.rows.truncate(limit);
            page.next = page.rows.last().map(|row| history::Cursor {
                created_at: row.created_at,
                id: row.id.clone(),
            });
        }
        Ok(page)
    }

    /// Reads the loaded rows again, with the search that is typed. As many rows stay loaded, so
    /// the list keeps its place.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        match self.page(None, self.rows.len().max(PAGE)) {
            Ok(page) => {
                self.rows = page.rows;
                self.next = page.next;
            }
            Err(error) => {
                self.rows.clear();
                self.next = None;
                self.message = Some(format!("The history could not be read: {error}"));
            }
        }
        self.search_ms = started.elapsed().as_secs_f64() * 1000.0;
        self.asked_at.set(0.0);
        self.total = history::count(&self.storage.database).unwrap_or(0);
        self.load_suggestions(cx);
        while self.row_focus.len() < self.rows.len() {
            self.row_focus.push(cx.focus_handle().tab_stop(true));
        }
        self.row_focus.truncate(self.rows.len());
        self.find_headings();
        self.settle_reader();
        cx.notify();
    }

    /// The timed pieces of an import. A dictation has no use for them in the detail view.
    pub(super) fn segments_of(&self, row: Option<&Row>) -> Vec<history::Segment> {
        let Some(row) = row.filter(|row| row.kind == "import") else {
            return Vec::new();
        };
        history::segments(&self.storage.database, &row.id).unwrap_or_default()
    }

    pub fn detail_segments(&self) -> &[history::Segment] {
        &self.detail_segments
    }

    pub(super) fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if query == self.query {
            return;
        }
        self.query = query;
        self.message = None;
        self.scroll.set_offset(Point::default());
        self.rows.clear();
        self.reload(cx);
        hook::record_event("history", "search");
    }

    /// Esc in the search: clears a query and says so. With nothing typed it returns false, and
    /// the caller moves the focus away.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.query.is_empty() {
            return false;
        }
        self.search_for("", window, cx);
        true
    }

    /// Types `query` into the search box like a user does.
    pub fn search_for(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.set_value(query.to_owned(), window, cx)
        });
        self.set_query(query.to_owned(), cx);
    }

    /// Adds the next page below the rows that show.
    pub fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some(cursor) = self.next.clone() else {
            return;
        };
        match self.page(Some(&cursor), PAGE) {
            Ok(page) => {
                self.rows.extend(page.rows);
                self.next = page.next;
            }
            Err(error) => {
                self.next = None;
                self.message = Some(format!("The history could not be read: {error}"));
            }
        }
        while self.row_focus.len() < self.rows.len() {
            self.row_focus.push(cx.focus_handle().tab_stop(true));
        }
        self.find_headings();
        hook::record_event("history", "more");
        cx.notify();
    }
}
