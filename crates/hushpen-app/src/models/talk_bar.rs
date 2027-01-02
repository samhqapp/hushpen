//! The bar that asks how long you talk: a thick bar filled with a liquid, from 10 seconds to 30
//! minutes. The front of the fill is a wave with a paler wave behind it. The pale one starts under
//! the solid part, so no gap can show between them.
//!
//! The waves flow only while the bar is drawn: each frame asks for the next one, so nothing runs
//! for a page or a window out of sight. The first time in a session two arrows beside the edge
//! drift apart, to show that it can be dragged.

use super::Models;
use super::helper::{TALK_QUESTION, aloud, stepped, talk_at};
use crate::hook;
use crate::motion;
use crate::theme::{self, Palette};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    App, Bounds, ContentMask, Context, FillOptions, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, PathBuilder,
    PathStyle, Pixels, Render, Rgba, Role, StatefulInteractiveElement, Styled, Subscription, Task,
    WeakEntity, Window, canvas, div, point, px,
};
use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

const HEIGHT: f32 = 60.0;
const RADIUS: f32 = 18.0;
/// One wave from crest to crest, and how far it swings to each side.
const PERIOD: f32 = 60.0;
const SWING: f32 = 4.5;
/// The middle of the front edge of the solid part and of the pale wave, and the back edge of the
/// pale wave, from the end of the fill.
const FRONT: f32 = -5.0;
const PALE_FRONT: f32 = 2.0;
const PALE_BACK: f32 = -24.0;
/// The fill at the first time, so the bar never looks empty.
const LEAST: f32 = 20.0;
/// How far the end of a full bar goes past the right edge, so no wave shows there.
const PAST_END: f32 = 18.0;
/// How long each wave takes for one period. The pale one flows the other way.
const FLOW: Duration = Duration::from_millis(2600);
const PALE_FLOW: Duration = Duration::from_millis(4200);
/// How much of the accent the pale wave has.
const PALE: f32 = 0.42;
/// The time between two frames of the flow. Each one draws the whole window again, and at 20 a
/// second a wave moves about one point, so more would cost work that nobody sees.
const FRAME: Duration = Duration::from_millis(50);

/// The two arrows beside the edge: one round, how often it plays, and the time between two frames
/// while it does.
const ROUND: Duration = Duration::from_secs(7);
const ROUNDS: u32 = 2;
const ARROW_FRAME: Duration = Duration::from_millis(33);
/// The side of the square that holds an arrow, and the thickness of its line.
const ARROW: f32 = 24.0;
const ARROW_LINE: f32 = 2.5;
/// The left side of each square from the end of the fill, and how far the arrows drift apart.
const ARROW_LEFT: f32 = -46.0;
const ARROW_RIGHT: f32 = 12.0;
const DRIFT: f32 = 8.0;
/// How strong the arrows are, and how far they are apart, at each second of a round.
const SHOWN: [(f32, f32); 6] = [
    (0.0, 0.0),
    (0.2, 0.0),
    (0.8, 1.0),
    (4.4, 1.0),
    (5.0, 0.0),
    (7.0, 0.0),
];
const APART: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.7, 0.0),
    (1.65, DRIFT),
    (2.6, 0.0),
    (3.55, DRIFT),
    (4.5, 0.0),
    (7.0, 0.0),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hint {
    /// The whole bar has not been in sight yet in this session.
    Waiting,
    /// The arrows play since this time.
    Since(Instant),
    Done,
}

/// The value between two `stops` at `at` seconds. It starts and ends each step slowly.
fn between(stops: &[(f32, f32)], at: f32) -> f32 {
    let Some(next) = stops.iter().position(|(when, _)| *when > at) else {
        return stops[stops.len() - 1].1;
    };
    let ((from, start), (to, end)) = (stops[next - 1], stops[next]);
    let t = (at - from) / (to - from);
    start + (end - start) * t * t * (3.0 - 2.0 * t)
}

/// How far the round corners cut into the bar at `y`.
fn corner(y: f32) -> f32 {
    let into = RADIUS - y.min(HEIGHT - y);
    if into <= 0.0 {
        return 0.0;
    }
    RADIUS - (RADIUS * RADIUS - into * into).max(0.0).sqrt()
}

/// One wave at `y`, `phase` periods into its flow, around `middle`.
fn wave(middle: f32, y: f32, phase: f32) -> f32 {
    middle + SWING * (TAU * (y / PERIOD - phase)).sin()
}

/// The left and the right edge of the solid part and of the pale wave at `y`, inside a bar `width`
/// wide whose fill ends at `end`.
fn edges(width: f32, end: f32, y: f32, phases: (f32, f32)) -> [(f32, f32); 2] {
    let (left, right) = (corner(y), width - corner(y));
    let inside = |from: f32, to: f32| {
        let from = from.clamp(left, right);
        (from, to.clamp(from, right))
    };
    [
        inside(0.0, wave(end + FRONT, y, phases.0)),
        inside(end + PALE_BACK, wave(end + PALE_FRONT, y, 0.5 - phases.1)),
    ]
}

/// Where the fill ends for a bar `width` wide at `place`.
fn end_of(width: f32, place: f32) -> f32 {
    (place * (width + PAST_END)).max(LEAST)
}

fn paint(
    bounds: Bounds<Pixels>,
    place: f32,
    phases: (f32, f32),
    accent: Rgba,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width);
    let end = end_of(width, place);
    let rows = (HEIGHT * 2.0) as usize;
    let at = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
    // The solid part goes over the start of the pale wave.
    for (part, color) in [(1, theme::faded(accent, PALE)), (0, accent)] {
        let edge = |row: usize| {
            let y = row as f32 / 2.0;
            (edges(width, end, y, phases)[part], y)
        };
        let mut path = PathBuilder::fill();
        let ((left, _), y) = edge(0);
        path.move_to(at(left, y));
        for row in 0..=rows {
            let ((_, right), y) = edge(row);
            path.line_to(at(right, y));
        }
        for row in (0..=rows).rev() {
            let ((left, _), y) = edge(row);
            path.line_to(at(left, y));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// The Lucide chevrons beside the edge, `apart` points from their place: a light one on the fill
/// and a dark one on the empty part. The bar cuts off what does not fit.
fn paint_arrows(
    bounds: Bounds<Pixels>,
    place: f32,
    apart: f32,
    colors: [Rgba; 2],
    window: &mut Window,
) {
    let end = end_of(f32::from(bounds.size.width), place);
    let top = (HEIGHT - ARROW) / 2.0;
    let left = [ARROW_LEFT - apart, ARROW_RIGHT + apart];
    let chevrons = [
        [(15.0, 18.0), (9.0, 12.0), (15.0, 6.0)],
        [(9.0, 18.0), (15.0, 12.0), (9.0, 6.0)],
    ];
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        for ((left, corners), color) in left.into_iter().zip(chevrons).zip(colors) {
            let mut path = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions::non_zero()));
            for line in corners.windows(2) {
                let outline = round_line(line[0], line[1]);
                let mut points = outline.into_iter().map(|(x, y)| {
                    point(
                        bounds.origin.x + px(end + left + x),
                        bounds.origin.y + px(top + y),
                    )
                });
                path.move_to(points.next().expect("a line has points"));
                points.for_each(|to| path.line_to(to));
                path.close();
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    });
}

/// The outline of a line with round ends.
fn round_line(from: (f32, f32), to: (f32, f32)) -> Vec<(f32, f32)> {
    const STEPS: usize = 12;
    let along = (to.1 - from.1).atan2(to.0 - from.0);
    let half = |(x, y): (f32, f32), start: f32| {
        (0..=STEPS).map(move |step| {
            let angle = start + PI * step as f32 / STEPS as f32;
            let reach = ARROW_LINE / 2.0;
            (x + reach * angle.cos(), y + reach * angle.sin())
        })
    };
    half(to, along - FRAC_PI_2)
        .chain(half(from, along + FRAC_PI_2))
        .collect()
}

pub(super) struct TalkBar {
    models: WeakEntity<Models>,
    focus: FocusHandle,
    /// Where the bar is on screen, from the last frame.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// A press on the bar holds it until the button comes up.
    dragged: bool,
    since: Instant,
    hint: Hint,
    /// The next frame of the flow. A new one takes the place of the old one.
    next: Option<Task<()>>,
    /// Starts the flow again when the window comes back.
    back: Option<Subscription>,
}

impl TalkBar {
    pub(super) fn new(models: WeakEntity<Models>, cx: &mut Context<Self>) -> Self {
        Self {
            models,
            focus: cx.focus_handle().tab_stop(true),
            bounds: Rc::default(),
            dragged: false,
            since: cx.background_executor().now(),
            hint: Hint::Waiting,
            next: None,
            back: None,
        }
    }

    /// How strong the arrows are now and how far apart, `None` when they do not show. They start
    /// once the whole bar is `seen`. Without motion they stand still until the first touch.
    fn arrows(&mut self, seen: bool, moves: bool, cx: &App) -> Option<(f32, f32)> {
        if self.hint == Hint::Done {
            return None;
        }
        if !moves {
            return Some((1.0, 0.0));
        }
        let now = cx.background_executor().now();
        let start = match self.hint {
            Hint::Since(start) => start,
            _ if seen => now,
            _ => return None,
        };
        let passed = now.saturating_duration_since(start);
        if passed >= ROUND * ROUNDS {
            self.hint = Hint::Done;
            return None;
        }
        self.hint = Hint::Since(start);
        let at = passed.as_secs_f32() % ROUND.as_secs_f32();
        let shown = between(&SHOWN, at);
        (shown > 0.0).then(|| (shown, between(&APART, at)))
    }

    /// Asks for the next frame, once this one is on the screen.
    fn flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.visibility().is_visible() {
            self.next = None;
            let bar = cx.weak_entity();
            self.back = Some(window.observe_window_visibility(move |visibility, _, cx| {
                if visibility.is_visible() {
                    let _ = bar.update(cx, |_, cx| cx.notify());
                }
            }));
            return;
        }
        self.back = None;
        let frame = match self.hint {
            Hint::Since(_) => ARROW_FRAME,
            _ => FRAME,
        };
        self.next = Some(cx.spawn(async move |bar, cx| {
            cx.background_executor().timer(frame).await;
            let _ = bar.update(cx, |bar, cx| {
                bar.next = None;
                cx.notify();
            });
        }));
    }

    /// Whether the bar waits for its next frame.
    #[cfg(test)]
    pub(super) fn flows(&self) -> bool {
        self.next.is_some()
    }

    /// The part of a period each wave has flowed.
    fn phases(&self, cx: &App) -> (f32, f32) {
        let passed = cx
            .background_executor()
            .now()
            .saturating_duration_since(self.since);
        let part = |period: Duration| {
            (passed.as_millis() % period.as_millis()) as f32 / period.as_millis() as f32
        };
        (part(FLOW), part(PALE_FLOW))
    }

    /// Every drag, click and key on the bar comes through here, and the first one ends the hint.
    fn set(&mut self, place: f32, cx: &mut Context<Self>) {
        if self.hint != Hint::Done {
            self.hint = Hint::Done;
            cx.notify();
        }
        let _ = self
            .models
            .update(cx, |models, cx| models.set_talk(place, cx));
    }

    fn set_from(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.bounds.get();
        self.set((x - bounds.left()) / bounds.size.width, cx);
    }
}

/// Follows a drag that started on the bar anywhere in the window.
fn follow_pointer(bar: &WeakEntity<TalkBar>, window: &mut Window) {
    window.on_mouse_event({
        let bar = bar.clone();
        move |event: &MouseMoveEvent, phase, _, cx| {
            if !phase.capture() {
                return;
            }
            let _ = bar.update(cx, |bar, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    bar.dragged = false;
                } else if bar.dragged {
                    bar.set_from(event.position.x, cx);
                }
            });
        }
    });
}

impl Render for TalkBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette: Palette = theme::palette(cx);
        let place = self
            .models
            .read_with(cx, |models, _| models.answers().talk)
            .unwrap_or(0.0);
        let moves = motion::animates(cx);
        let phases = if moves { self.phases(cx) } else { (0.0, 0.0) };
        let bounds = Rc::clone(&self.bounds);
        let bar = cx.weak_entity();
        let focused = window.last_input_was_keyboard() && self.focus.is_focused(window);
        div()
            .id(hook::id("models", "helper.talk"))
            .test_support()
            .role(Role::Slider)
            .aria_label(TALK_QUESTION)
            .aria_value(aloud(talk_at(place)))
            .aria_numeric_value(f64::from(place))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(1.0)
            .track_focus(&self.focus)
            .w_full()
            .h(px(HEIGHT))
            .rounded(px(RADIUS))
            .cursor_ew_resize()
            .bg(if focused {
                palette.focus()
            } else {
                palette.control
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|bar, event: &MouseDownEvent, _, cx| {
                    bar.dragged = true;
                    bar.set_from(event.position.x, cx);
                }),
            )
            .on_key_down(cx.listener(move |bar, event: &KeyDownEvent, _, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => stepped(place, false),
                    "right" | "up" => stepped(place, true),
                    "home" => 0.0,
                    "end" => 1.0,
                    _ => return,
                };
                bar.set(next, cx);
                cx.stop_propagation();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, (), window, cx| {
                        bounds.set(area);
                        paint(area, place, phases, palette.accent_mark, window);
                        follow_pointer(&bar, window);
                        let sight = window.content_mask().bounds;
                        let seen = sight.top() <= area.top() && area.bottom() <= sight.bottom();
                        let arrows = bar.update(cx, |bar, cx| bar.arrows(seen, moves, cx));
                        if let Ok(Some((shown, apart))) = arrows {
                            let colors = [palette.on_accent, palette.label_secondary]
                                .map(|color| theme::faded(color, shown));
                            paint_arrows(area, place, apart, colors, window);
                        }
                        // Scrolled out of sight, the bar waits for the scroll that brings it back.
                        if moves && area.intersects(&sight) {
                            let _ = bar.update(cx, |bar, cx| bar.flow(window, cx));
                        }
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 700.0;

    /// At every height, time and place, the pale wave starts under the solid part and both stay
    /// inside the bar.
    #[test]
    fn no_gap_shows_between_the_two_waves() {
        for place in [0.0, 0.05, 0.28, 0.5, 0.97, 1.0, 1.09] {
            for step in 0..40 {
                let phases = (step as f32 / 40.0, (step * 7 % 40) as f32 / 40.0);
                for row in 0..=60 {
                    let y = row as f32;
                    let [solid, pale] = edges(WIDTH, end_of(WIDTH, place), y, phases);
                    let bar = (corner(y), WIDTH - corner(y));
                    for (from, to) in [solid, pale] {
                        assert!(from >= bar.0 && from <= to && to <= bar.1);
                    }
                    assert_eq!(solid.0, bar.0);
                    assert!(pale.0 <= solid.1, "{place} {phases:?} {y}");
                }
            }
        }
    }

    #[test]
    fn the_bar_is_never_empty_and_full_at_the_end() {
        let middle = HEIGHT / 2.0;
        let [least, _] = edges(WIDTH, end_of(WIDTH, 0.0), middle, (0.0, 0.0));
        assert!(least.1 > 10.0);
        for step in 0..40 {
            let phases = (step as f32 / 40.0, 0.0);
            let [full, _] = edges(WIDTH, end_of(WIDTH, 1.0), middle, phases);
            assert_eq!(full.1, WIDTH);
        }
    }

    #[test]
    fn the_arrows_drift_apart_twice_in_a_round() {
        let at = |stops: &[(f32, f32)], second: f32| between(stops, second);
        for (second, shown, apart) in [
            (0.1, 0.0, 0.0),
            (0.5, 0.5, 0.0),
            (1.65, 1.0, DRIFT),
            (2.6, 1.0, 0.0),
            (3.55, 1.0, DRIFT),
            (5.5, 0.0, 0.0),
        ] {
            assert!((at(&SHOWN, second) - shown).abs() < 0.001, "{second}");
            assert!((at(&APART, second) - apart).abs() < 0.001, "{second}");
        }
    }

    /// The bar and what its arrows do `millis` later.
    fn arrows(
        cx: &mut gpui_kit::TestAppContext,
        bar: &gpui_kit::Entity<TalkBar>,
        millis: u64,
        seen: bool,
        moves: bool,
    ) -> Option<(f32, f32)> {
        cx.executor().advance_clock(Duration::from_millis(millis));
        bar.update(cx, |bar, cx| bar.arrows(seen, moves, cx))
    }

    #[gpui_kit::test]
    fn the_arrows_play_two_rounds_once_the_whole_bar_is_seen(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let bar = cx.new(|cx| TalkBar::new(WeakEntity::new_invalid(), cx));
        assert_eq!(arrows(cx, &bar, 9000, false, true), None);
        assert_eq!(arrows(cx, &bar, 0, true, true), None, "the round starts");
        for round in 0..ROUNDS {
            let (shown, apart) = arrows(cx, &bar, 1650, true, true).expect("they show");
            assert!((shown - 1.0).abs() < 0.001 && (apart - DRIFT).abs() < 0.01);
            assert_eq!(arrows(cx, &bar, 4350, true, true), None, "{round}: a rest");
            arrows(cx, &bar, 1000, true, true);
        }
        assert_eq!(bar.read_with(cx, |bar, _| bar.hint), Hint::Done);
        assert_eq!(arrows(cx, &bar, 1650, true, true), None, "no third round");
    }

    #[gpui_kit::test]
    fn the_first_touch_ends_the_arrows(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        for moves in [true, false] {
            let bar = cx.new(|cx| TalkBar::new(WeakEntity::new_invalid(), cx));
            arrows(cx, &bar, 0, true, moves);
            let shown = arrows(cx, &bar, 1000, true, moves);
            assert!(shown.is_some());
            if !moves {
                assert_eq!(shown, Some((1.0, 0.0)), "still with Reduce Motion");
                assert_eq!(arrows(cx, &bar, 60_000, true, moves), shown);
            }
            bar.update(cx, |bar, cx| bar.set(0.5, cx));
            assert_eq!(arrows(cx, &bar, 1000, true, moves), None);
        }
    }
}
