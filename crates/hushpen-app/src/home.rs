//! Home: the tab row of the title bar, the four numbers, the words-per-day map, and under them
//! Quick settings beside the five newest transcripts with the transcript search. The search is
//! the one of History: the same words, the same rows, so "Show all" opens History on the rest.
//! The numbers come from the daily totals of the history store, so they stay after Clear all.
//! They are read on this computer and never sent anywhere.

use crate::dictation::Dictation;
use crate::files::{Files, Mode};
use crate::history::{History, day, panel};
use crate::hook;
use crate::motion;
use crate::settings::{self, Settings};
use crate::shell::Shell;
use crate::theme::{self, BODY, BUTTON, Palette, STAT, StyledType, radius, size, space};
use crate::ui;
use crate::views::View;
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, FontFeatures,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Render, Rgba, Role,
    StatefulInteractiveElement, Styled, Window, div, px, svg,
};
use hushpen_store::history::{self, DayTotal, Row};
use std::sync::Arc;
use std::time::Duration;

/// The typing speed the time saved compares with, in words per minute.
const TYPING_WPM: f64 = 40.0;
/// How many transcripts the Recent group shows.
const RECENT: usize = 5;
/// How many weeks the map shows, the current one last: a year, at every window size.
const WEEKS: i64 = 52;
const CELL_GAP: f32 = 3.0;
const CELL_RADIUS: f32 = 3.0;
/// Words in a day at which a cell takes the next stronger fill.
const LEVELS: [i64; 3] = [250, 550, 850];
const TAB_WIDTH: f32 = 92.0;
const COPY_WIDTH: f32 = 28.0;
/// Quick settings takes this part of the page, and never less than its longest row needs.
const QUICK_PART: f32 = 0.384;
const QUICK_LEAST: f32 = 300.0;
const COUNT_UP: Duration = Duration::from_millis(900);
/// A map cell fades in over `CELL_IN`, each week column `CELL_STEP` after the one before.
const CELL_IN: f32 = 320.0;
const CELL_STEP: f32 = 14.0;
const COPIED_FOR: Duration = Duration::from_millis(1500);
const ROW_GROUP: &str = "home-recent-row";

/// The day the pixel baselines take as today (0: the real today), so a Home render with seeded
/// history does not move with the date.
#[cfg(feature = "pixel-tests")]
pub static PIXEL_TODAY: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub enum HomeRequest {
    ShowHistory,
    Open(String),
}

pub struct Home {
    history: Entity<History>,
    /// What Quick settings reads. The shell sets it.
    pub(crate) quick: Option<(Entity<Settings>, Option<Entity<Dictation>>)>,
    more_focus: FocusHandle,
    copy_focus: Vec<FocusHandle>,
    /// The history revision and row count the numbers were read at.
    seen: Option<(u64, i64)>,
    days: Vec<DayTotal>,
    today: i64,
    recent: Vec<Row>,
    /// The search as typed in the field, without the spaces around it.
    query: String,
    /// The newest rows the search finds. Empty while nothing is typed.
    found: Vec<Row>,
    copied: Option<String>,
    copy_generation: u64,
}

impl EventEmitter<HomeRequest> for Home {}

impl Home {
    pub fn new(history: Entity<History>, cx: &mut Context<Self>) -> Self {
        cx.observe(&history, |home, _, cx| home.follow(cx)).detach();
        let mut home = Self {
            history,
            quick: None,
            more_focus: cx.focus_handle().tab_stop(true),
            copy_focus: (0..RECENT)
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            seen: None,
            days: Vec::new(),
            today: 0,
            recent: Vec::new(),
            query: String::new(),
            found: Vec::new(),
            copied: None,
            copy_generation: 0,
        };
        home.follow(cx);
        home
    }

    /// Takes the rows of the search from History, which already read them.
    fn follow_search(&mut self, cx: &mut Context<Self>) {
        let history = self.history.read(cx);
        let query = history.query().trim().to_owned();
        let found = if query.is_empty() {
            Vec::new()
        } else {
            history.rows().iter().take(RECENT).cloned().collect()
        };
        if query != self.query || found != self.found {
            (self.query, self.found) = (query, found);
            cx.notify();
        }
    }

    /// Reads the totals and the newest rows again, only when the history changed.
    fn follow(&mut self, cx: &mut Context<Self>) {
        self.follow_search(cx);
        let history = self.history.read(cx);
        let key = (
            history.controller().read(cx).history_revision(),
            history.total(),
        );
        if self.seen == Some(key) {
            return;
        }
        let db = &history.storage().database;
        let days = history::daily_totals(db);
        let today = history::today(db);
        #[cfg(feature = "pixel-tests")]
        let today =
            today.map(
                |today| match PIXEL_TODAY.load(std::sync::atomic::Ordering::Relaxed) {
                    0 => today,
                    pinned => pinned,
                },
            );
        let page = history::page(db, "", None, RECENT * 4);
        self.seen = Some(key);
        match (days, today) {
            (Ok(days), Ok(today)) => (self.days, self.today) = (days, today),
            (Err(error), _) | (_, Err(error)) => log::warn!("could not read the totals: {error}"),
        }
        match page {
            Ok(page) => {
                self.recent = page
                    .rows
                    .into_iter()
                    .filter(|row| row.kind != "read" && row.status == "completed")
                    .take(RECENT)
                    .collect();
            }
            Err(error) => log::warn!("could not read the newest transcripts: {error}"),
        }
        cx.notify();
    }

    fn copy(&mut self, id: String, cx: &mut Context<Self>) {
        let copied = self
            .history
            .update(cx, |history, cx| history.copy(Some(&id), cx));
        if copied.is_err() {
            return;
        }
        self.copied = Some(id);
        self.copy_generation += 1;
        let generation = self.copy_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |home, cx| {
                if home.copy_generation == generation {
                    home.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

/// The numbers of the tiles, from the daily totals.
#[derive(Debug, Default, PartialEq)]
struct Stats {
    words: i64,
    words_week: i64,
    speech_ms: i64,
    streak: i64,
    best: i64,
}

fn stats(days: &[DayTotal], today: i64) -> Stats {
    let mut stats = Stats::default();
    let mut run = 0;
    let mut last = None;
    for day in days {
        stats.words += day.words;
        stats.speech_ms += day.speech_ms;
        if day.day > today - 7 {
            stats.words_week += day.words;
        }
        run = if last == Some(day.day - 1) {
            run + 1
        } else {
            1
        };
        stats.best = stats.best.max(run);
        last = Some(day.day);
    }
    // A streak still counts today before the first dictation of the day.
    if last.is_some_and(|last| last >= today - 1) {
        stats.streak = run;
    }
    stats
}

impl Stats {
    fn wpm(&self) -> f64 {
        if self.speech_ms == 0 {
            return 0.0;
        }
        self.words as f64 / (self.speech_ms as f64 / 60_000.0)
    }

    fn saved_minutes(&self) -> f64 {
        (self.words as f64 / TYPING_WPM - self.speech_ms as f64 / 60_000.0).max(0.0)
    }
}

/// 12480 as "12,480".
fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n), if n == 1 { one } else { many })
}

/// The time saved as a number and its unit, such as ("18.6", "h").
fn saved(minutes: f64) -> (String, String) {
    if minutes < 60.0 {
        ((minutes.round() as i64).to_string(), "min".to_owned())
    } else {
        (format!("{:.1}", minutes / 60.0), "h".to_owned())
    }
}

fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

fn faded(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: color.a * alpha,
        ..color
    }
}

/// The Home | Transcribe | Read aloud tabs at the right of the title bar, on Home and on the
/// Manual view behind the two other tabs. The control keeps the hook id of the old mode
/// control, so `files.mode.transcribe` and `files.mode.readAloud` still name the same tabs.
pub fn tabs(
    shell: &Entity<Shell>,
    files: Option<&Entity<Files>>,
    active: View,
    focus: &FocusHandle,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let files = files?.read(cx);
    let mut choices = vec![("home", "Home"), (Mode::Transcribe.key(), "Transcribe")];
    if files.read_aloud().is_some() {
        choices.push((Mode::ReadAloud.key(), "Read aloud"));
    }
    let chosen = if active == View::Home {
        "home"
    } else {
        files.mode().key()
    };
    let shell = shell.clone();
    Some(ui::segmented(
        theme::palette(cx),
        hook::id("files", "mode"),
        "Home tabs",
        &choices,
        TAB_WIDTH,
        chosen,
        focus,
        move |key, _, cx| shell.update(cx, |shell, cx| shell.open_tab(key, cx)),
    ))
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let stats = stats(&self.days, self.today);
        let count = motion::enter("home.count", COUNT_UP, window, cx);
        let page = crate::window_chrome::page_width(window);
        let map_length = Duration::from_millis((CELL_IN + CELL_STEP * (WEEKS - 1) as f32) as u64);
        let map_time = motion::enter_even("home.map", map_length, window, cx);
        // The list fades when a search starts or ends, not again with each letter.
        let searching = !self.query.is_empty();
        let fade = motion::change("home.search", searching, motion::FAST, window, cx);
        let quick_width = quick_width(page);
        let quick = self.quick.clone().map(|(settings, dictation)| {
            div()
                .flex_none()
                .flex()
                .w(px(quick_width))
                .child(settings::quick(
                    &settings,
                    dictation.as_ref(),
                    quick_width,
                    cx,
                ))
        });
        div()
            .id(hook::id("home", "view"))
            .test_support()
            .flex()
            .flex_col()
            .gap(px(size::CARD_GAP))
            .w_full()
            .child(self.numbers(palette, &stats, count))
            .child(self.map(
                palette,
                cell(page),
                map_time * map_length.as_millis() as f32,
            ))
            // Both cards are as high as the higher one.
            .child(
                div()
                    .flex()
                    .gap(px(size::CARD_GAP))
                    .w_full()
                    .children(quick)
                    .child(self.recent_list(palette, fade, window, cx)),
            )
    }
}

/// The width of Quick settings on a page this wide. Recent takes the rest.
fn quick_width(page: Pixels) -> f32 {
    ((f32::from(page) - size::CARD_GAP) * QUICK_PART)
        .floor()
        .max(QUICK_LEAST)
}

/// The side of a map cell on a page this wide: the largest half pixel with which a year fits.
/// The columns then spread over the width, so the last one ends on the line of the text.
fn cell(page: Pixels) -> f32 {
    let room = f32::from(page) - 2.0 * (size::ROW_PADDING + space::HAIRLINE) + CELL_GAP;
    ((room / WEEKS as f32 - CELL_GAP) * 2.0).floor() / 2.0
}

impl Home {
    /// The four numbers, straight on the page with no card.
    fn numbers(&self, palette: Palette, stats: &Stats, count: f32) -> impl IntoElement {
        let up = |n: i64| (n as f32 * count).round() as i64;
        let wpm = stats.wpm();
        let streak = up(stats.streak);
        let (saved_number, saved_unit) = saved(stats.saved_minutes() * f64::from(count));
        // (hook key, icon, label, number, unit, secondary line).
        let tiles = [
            (
                "words",
                IconName::TextAlignStart,
                "Words",
                grouped(up(stats.words)),
                String::new(),
                format!("{} this week", grouped(stats.words_week)),
            ),
            (
                "speed",
                IconName::Gauge,
                "Speed",
                ((wpm * f64::from(count)).round() as i64).to_string(),
                "words/min".to_owned(),
                format!("{:.1}x typing speed", wpm / TYPING_WPM),
            ),
            (
                "streak",
                IconName::Flame,
                "Days in a row",
                grouped(streak),
                if streak == 1 { "day" } else { "days" }.to_owned(),
                format!("Best: {}", plural(stats.best, "day", "days")),
            ),
            (
                "saved",
                IconName::Hourglass,
                "Time saved",
                saved_number,
                saved_unit,
                format!("vs typing at {TYPING_WPM}/min"),
            ),
        ];
        div()
            .flex()
            .gap(px(space::LG))
            .w_full()
            .children(
                tiles
                    .into_iter()
                    .map(|(key, icon, label, number, unit, sub)| {
                        div()
                            .id(hook::id("home", key))
                            .test_support()
                            .role(Role::Group)
                            .aria_label(format!("{label}: {number} {unit}"))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(space::XS))
                            .py(px(space::SM))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::SM))
                                    .min_w_0()
                                    .text_token(BODY)
                                    .text_color(palette.label_secondary)
                                    .child(
                                        svg()
                                            .path(icon.path())
                                            .size(px(size::QUIET_ICON))
                                            .flex_none()
                                            .text_color(palette.label_secondary),
                                    )
                                    .child(div().min_w_0().truncate().child(label)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap(px(4.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_token(STAT)
                                            .font_features(tabular())
                                            .text_color(palette.label)
                                            .flex_none()
                                            .child(number),
                                    )
                                    // In a narrow window the unit gives way, never the number.
                                    .children((!unit.is_empty()).then(|| {
                                        ui::title(palette)
                                            .min_w_0()
                                            .text_color(palette.label_secondary)
                                            .child(unit)
                                    })),
                            )
                            .child(
                                ui::title(palette)
                                    .text_color(palette.label_secondary)
                                    .child(sub),
                            )
                    }),
            )
    }

    /// One column a week, Monday on top, this week last, in cells of `side` pixels. `elapsed` is
    /// how far the draw-in has come, in milliseconds.
    fn map(&self, palette: Palette, side: f32, elapsed: f32) -> impl IntoElement {
        let empty = palette.control;
        let dark = palette.appearance.is_dark();
        let level = |words: i64| -> Rgba {
            let alpha = match LEVELS.iter().position(|limit| words < *limit) {
                Some(0) => {
                    if dark {
                        0.28
                    } else {
                        0.22
                    }
                }
                Some(1) => {
                    if dark {
                        0.5
                    } else {
                        0.45
                    }
                }
                Some(_) => {
                    if dark {
                        0.75
                    } else {
                        0.7
                    }
                }
                None => 1.0,
            };
            faded(palette.accent, alpha)
        };
        // 1970-01-01 was a Thursday, so day + 3 counts from a Monday.
        let start = self.today - (self.today + 3).rem_euclid(7) - (WEEKS - 1) * 7;
        let words_on = |day: i64| {
            self.days
                .binary_search_by_key(&day, |total| total.day)
                .map_or(0, |at| self.days[at].words)
        };
        let columns = (0..WEEKS).map(|week| {
            let shown = ((elapsed - week as f32 * CELL_STEP) / CELL_IN).clamp(0.0, 1.0);
            div()
                .flex()
                .flex_col()
                .gap(px(CELL_GAP))
                .flex_none()
                .children((0..7).map(move |weekday| {
                    let day = start + week * 7 + weekday;
                    let words = words_on(day);
                    let cell = div().size(px(side)).rounded(px(CELL_RADIUS));
                    if day > self.today {
                        return cell;
                    }
                    let cell = cell.bg(if words > 0 { level(words) } else { empty });
                    if shown < 1.0 {
                        cell.opacity(shown)
                    } else {
                        cell
                    }
                }))
        });
        let today_words = words_on(self.today);
        let today = ui::value(palette)
            .font_features(tabular())
            .child(format!("Today: {}", plural(today_words, "word", "words")));
        ui::group_frame(hook::id("home", "map"), palette)
            .child(ui::card_head(
                palette,
                hook::id("home", "map.heading"),
                "Words per day",
                format!("Last {WEEKS} weeks"),
                Some(today.into_any_element()),
            ))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .w_full()
                    .px(px(size::ROW_PADDING))
                    .pb(px(space::XL))
                    .children(columns),
            )
    }

    /// The height of the newest transcripts. A search with fewer rows keeps it, so the field
    /// under them stays where the person types.
    fn recent_height(&self) -> f32 {
        let rows = self.recent.len().max(1) as f32;
        rows * size::CARD_ROW_HEIGHT + (rows - 1.0) * f32::from(theme::hairline())
    }

    /// The newest transcripts, or what the search finds, and the search field under them. `fade`
    /// is how far the rows have come in, from 0 to 1.
    fn recent_list(
        &self,
        palette: Palette,
        fade: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let searching = !self.query.is_empty();
        let shown = if searching { &self.found } else { &self.recent };
        let (heading, about) = if searching {
            ("Results", "What the search finds.")
        } else {
            ("Recent", "Your last dictations.")
        };
        let more = div()
            .id(hook::id("home", "more"))
            .test_support()
            .role(Role::Link)
            .aria_label("Show all")
            .track_focus(&self.more_focus)
            .flex_none()
            .cursor_pointer()
            .text_token(BUTTON)
            .text_color(palette.accent)
            .hover(|style| style.underline())
            .focus_visible(|style| style.underline())
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(HomeRequest::ShowHistory)))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.emit(HomeRequest::ShowHistory);
                    cx.stop_propagation();
                }
            }))
            .child("Show all");
        let mut rows = div()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(self.recent_height()));
        if shown.is_empty() {
            let text = if searching {
                format!("No transcripts match \u{201c}{}\u{201d}.", self.query)
            } else {
                "Your dictations show up here.".to_owned()
            };
            rows = rows.child(
                ui::title(palette)
                    .id(hook::id("home", "recent.empty"))
                    .test_support()
                    .aria_label(text.clone())
                    .px(px(size::ROW_PADDING))
                    .py(px(space::MD))
                    .text_color(palette.label_secondary)
                    .child(text),
            );
        }
        for (index, row) in shown.iter().enumerate() {
            if index > 0 {
                rows = rows.child(ui::line(palette));
            }
            let copying = self.copy_focus[index].is_focused(window);
            rows = rows.child(self.recent_row(palette, index, row, copying, cx));
        }
        let rows = motion::arrive(rows, fade, 0.0);
        let search = div()
            .flex_none()
            .px(px(size::ROW_PADDING))
            .py(px((size::CARD_ROW_HEIGHT - size::BUTTON_HEIGHT) / 2.0))
            .child(ui::search_field(
                palette,
                hook::id("home", "search"),
                "Search transcripts",
                self.history.read(cx).search_input(),
            ));
        ui::group_frame(hook::id("home", "recent"), palette)
            .flex_1()
            .min_w_0()
            .child(ui::card_head(
                palette,
                hook::id("home", "recent.heading"),
                heading,
                about,
                Some(more.into_any_element()),
            ))
            .child(ui::line(palette))
            .child(rows)
            .child(ui::line(palette))
            .child(search)
    }

    /// One line: the text and when it was said. Copy takes the place of the time under the
    /// pointer, while it has the keyboard focus (`copying`), and while it says Copied.
    fn recent_row(
        &self,
        palette: Palette,
        index: usize,
        row: &Row,
        copying: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copied = self.copied.as_deref() == Some(row.id.as_str());
        let id = row.id.clone();
        let copy = div()
            .id(hook::indexed("home", "copy", index))
            .test_support()
            .role(Role::Button)
            .aria_label(if copied { "Copied" } else { "Copy" })
            .track_focus(&self.copy_focus[index])
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(COPY_WIDTH))
            .h(px(size::BUTTON_HEIGHT))
            .rounded(px(radius::BUTTON))
            .bg(palette.control)
            .cursor_pointer()
            .child(ui::swap_icon(
                &hook::indexed("home", "copy", index),
                [IconName::Copy, IconName::Check],
                [palette.label, palette.success],
                size::QUIET_ICON,
                copied,
            ))
            .on_click(cx.listener({
                let id = id.clone();
                move |home, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    home.copy(id.clone(), cx);
                }
            }))
            .on_key_down(cx.listener({
                let id = id.clone();
                move |home, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        home.copy(id.clone(), cx);
                    }
                }
            }));
        let time = ui::value(palette)
            .font_features(tabular())
            .child(day::with_time(row.created_at, self.today));
        let (copy, time) = if copied || copying {
            (copy, time.invisible())
        } else {
            (
                copy.invisible()
                    .group_hover(ROW_GROUP, |style| style.visible()),
                time.group_hover(ROW_GROUP, |style| style.invisible()),
            )
        };
        let row_id = hook::indexed("home", "row", index);
        div()
            .relative()
            .child(ui::hover_fill(&row_id, palette.hover(), 0.0))
            .id(row_id)
            .test_support()
            .group(ROW_GROUP)
            .flex()
            .items_center()
            .gap(px(space::LG))
            .w_full()
            .flex_none()
            .h(px(size::CARD_ROW_HEIGHT))
            .px(px(size::ROW_PADDING))
            .cursor_pointer()
            .active(move |style| style.bg(palette.hover()))
            .on_click(
                cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(HomeRequest::Open(id.clone()))),
            )
            .child(
                ui::title(palette)
                    .flex_1()
                    .min_w_0()
                    .child(panel::title(row)),
            )
            .child(
                div().relative().flex_none().child(time).child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(copy),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: i64, words: i64) -> DayTotal {
        DayTotal {
            day,
            words,
            dictations: 1,
            speech_ms: 60_000,
        }
    }

    #[test]
    fn the_map_shows_a_year_at_every_window_size() {
        let page = |window: f32, margin: f32| px(window - space::SIDEBAR_WIDTH - 2.0 * margin);
        for (window, margin, side) in [
            (940.0, space::XXL, 8.5),
            (1034.0, 29.0, 10.5),
            (space::WINDOW_WIDTH, space::PAGE_MARGIN, 12.5),
            (1410.0, space::PAGE_MARGIN + 13.0, 17.0),
        ] {
            let page = page(window, margin);
            assert_eq!(cell(page), side, "in a window {window} wide");
            let year = WEEKS as f32 * (side + CELL_GAP) - CELL_GAP;
            let room = f32::from(page) - 2.0 * size::ROW_PADDING;
            assert!(year <= room && room - year < 0.6 * WEEKS as f32, "{window}");
        }
    }

    #[test]
    fn quick_settings_keeps_the_room_its_rows_need() {
        assert_eq!(quick_width(px(660.0)), QUICK_LEAST);
        assert_eq!(quick_width(px(869.0)), 326.0);
        assert_eq!(quick_width(px(1078.0)), 407.0);
    }

    #[test]
    fn the_streak_runs_to_today_or_yesterday_and_the_best_run_stays() {
        let days = [day(1, 10), day(2, 10), day(3, 10), day(9, 5), day(10, 5)];
        let today = stats(&days, 10);
        assert_eq!((today.streak, today.best), (2, 3));
        assert_eq!(stats(&days, 11).streak, 2, "no dictation yet today");
        assert_eq!(stats(&days, 12).streak, 0);
        assert_eq!((today.words, today.words_week), (40, 10));
        assert_eq!(saved(45.0), ("45".to_owned(), "min".to_owned()));
        assert_eq!(saved(90.0), ("1.5".to_owned(), "h".to_owned()));
        assert_eq!(grouped(12_480), "12,480");
        assert_eq!(grouped(999), "999");
    }
}
