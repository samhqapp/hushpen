//! The bar that asks how long you talk: a thick bar filled with a liquid, from 10 seconds to 30
//! minutes. The front of the fill is a wave with a paler wave behind it. The pale one starts under
//! the solid part, so no gap can show between them.
//!
//! The waves flow only while the bar is drawn: each frame asks for the next one, so nothing runs
//! for a page or a window out of sight. The first time in a session the bar moves forward and
//! back twice by itself, to show that it can be dragged.

use super::Models;
use super::helper::{TALK_QUESTION, aloud, stepped, talk_at};
use crate::hook;
use crate::motion;
use crate::theme::{self, Palette};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    App, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, PathBuilder, Pixels, Render, Rgba, Role,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, canvas, div, point,
    px,
};
use std::cell::Cell;
use std::f32::consts::TAU;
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

/// The nudge starts this long after the bar first shows.
const NUDGE_WAIT: Duration = Duration::from_millis(500);
const NUDGE: Duration = Duration::from_millis(2200);
/// When, in the time of the nudge, and how far, in widths of the bar.
const NUDGE_STOPS: [(f32, f32); 5] = [
    (0.0, 0.0),
    (0.22, 0.09),
    (0.48, 0.0),
    (0.7, 0.05),
    (1.0, 0.0),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Nudge {
    /// Not shown yet in this session.
    Waiting,
    /// The bar first showed at this time.
    Since(Instant),
    /// A press stopped it here, and the bar goes back to its place.
    Back(f32, Instant),
    Done,
}

/// How far the nudge moves the bar `passed` after it started.
fn nudged(passed: Duration) -> f32 {
    let at = passed.as_secs_f32() / NUDGE.as_secs_f32();
    let Some(next) = NUDGE_STOPS.iter().position(|(when, _)| *when > at) else {
        return 0.0;
    };
    let ((from, start), (to, end)) = (NUDGE_STOPS[next - 1], NUDGE_STOPS[next]);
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

pub(super) struct TalkBar {
    models: WeakEntity<Models>,
    focus: FocusHandle,
    /// Where the bar is on screen, from the last frame.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// A press on the bar holds it until the button comes up.
    dragged: bool,
    since: Instant,
    nudge: Nudge,
    /// Any key stops the nudge, wherever the focus is.
    keys: Option<Subscription>,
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
            nudge: Nudge::Waiting,
            keys: Some(cx.observe_keystrokes(|bar, _, _, cx| bar.stop_nudge(cx))),
            next: None,
            back: None,
        }
    }

    /// How far the nudge moves the bar now.
    fn nudge(&mut self, cx: &App) -> f32 {
        let now = cx.background_executor().now();
        match self.nudge {
            Nudge::Waiting => {
                self.nudge = Nudge::Since(now);
                return 0.0;
            }
            Nudge::Since(start) => {
                let passed = now.saturating_duration_since(start);
                if passed < NUDGE_WAIT + NUDGE {
                    return nudged(passed.saturating_sub(NUDGE_WAIT));
                }
            }
            Nudge::Back(from, start) => {
                let passed = now.saturating_duration_since(start).as_secs_f32();
                let at = passed / motion::SLIDE.as_secs_f32();
                if at < 1.0 {
                    return from * (1.0 - motion::ease_out(at));
                }
            }
            Nudge::Done => return 0.0,
        }
        self.nudge = Nudge::Done;
        self.keys = None;
        0.0
    }

    /// A press or a key ends the nudge. The bar goes back from where it is.
    fn stop_nudge(&mut self, cx: &mut Context<Self>) {
        let Nudge::Since(start) = self.nudge else {
            return;
        };
        let now = cx.background_executor().now();
        let shift = nudged(
            now.saturating_duration_since(start)
                .saturating_sub(NUDGE_WAIT),
        );
        self.nudge = if shift > 0.0 {
            Nudge::Back(shift, now)
        } else {
            Nudge::Done
        };
        cx.notify();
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
        let moves = matches!(self.nudge, Nudge::Back(..))
            || matches!(self.nudge, Nudge::Since(start)
                if cx.background_executor().now().saturating_duration_since(start) >= NUDGE_WAIT);
        if moves {
            self.next = None;
            let id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(id));
            return;
        }
        self.next = Some(cx.spawn(async move |bar, cx| {
            cx.background_executor().timer(FRAME).await;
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

    fn set(&self, place: f32, cx: &mut Context<Self>) {
        let _ = self
            .models
            .update(cx, |models, cx| models.set_talk(place, cx));
    }

    fn set_from(&self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.bounds.get();
        self.set((x - bounds.left()) / bounds.size.width, cx);
    }
}

/// Follows a drag that started on the bar anywhere in the window, and lets any press end the nudge.
fn follow_pointer(bar: &WeakEntity<TalkBar>, window: &mut Window) {
    window.on_mouse_event({
        let bar = bar.clone();
        move |_: &MouseDownEvent, phase, _, cx| {
            if phase.capture() {
                let _ = bar.update(cx, |bar, cx| bar.stop_nudge(cx));
            }
        }
    });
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
        let shift = if moves { self.nudge(cx) } else { 0.0 };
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
                        paint(area, place + shift, phases, palette.accent, window);
                        follow_pointer(&bar, window);
                        // Scrolled out of sight, the bar waits for the scroll that brings it back.
                        if moves && area.intersects(&window.content_mask().bounds) {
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
    fn the_nudge_goes_forward_and_back_twice() {
        let at = |part: f32| nudged(NUDGE.mul_f32(part));
        assert!(at(0.0).abs() < 0.001);
        assert!((at(0.22) - 0.09).abs() < 0.001);
        assert!(at(0.48).abs() < 0.001);
        assert!((at(0.7) - 0.05).abs() < 0.001);
        assert_eq!(at(1.0), 0.0);
        assert_eq!(at(2.0), 0.0);
    }

    #[gpui_kit::test]
    fn a_press_ends_the_nudge_for_the_session(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let bar = cx.new(|cx| TalkBar::new(WeakEntity::new_invalid(), cx));
        let frame = |cx: &mut gpui_kit::TestAppContext, millis: u64| {
            cx.executor().advance_clock(Duration::from_millis(millis));
            bar.update(cx, |bar, cx| bar.nudge(cx))
        };
        assert_eq!(frame(cx, 0), 0.0);
        assert_eq!(frame(cx, 400), 0.0, "it waits a moment");
        let there = frame(cx, 584);
        assert!((there - 0.09).abs() < 0.001, "{there}");
        bar.update(cx, |bar, cx| bar.stop_nudge(cx));
        let back = frame(cx, 60);
        assert!(back > 0.0 && back < there, "it eases back: {back}");
        assert_eq!(frame(cx, 200), 0.0);
        assert_eq!(bar.read_with(cx, |bar, _| bar.nudge), Nudge::Done);
        assert_eq!(frame(cx, 1000), 0.0, "no second time");
    }
}
