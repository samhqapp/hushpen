//! The motion of the flow bar, frame by frame: how it comes and goes, and that no change of
//! state jumps.

use super::*;
use crate::flow_bar::working::{self, Stage};
use crate::motion::HAZE;
use hushpen_core::flow_bar::BarState;

const FRAME_MS: u64 = 16;

/// The most a frame of 16 ms may change. The shortest fade is 144 ms, so its steps are limited
/// and smooth, not zero.
const MAX_FADE_STEP: f32 = 0.18;
const MAX_PRESENCE_STEP: f32 = 0.31;
const MAX_SCALE_STEP: f32 = 0.05;
const MAX_BLUR_STEP: f32 = 1.6;
/// The share of a size change one frame may cover, and the most the first frame may move.
const MAX_WIDTH_SHARE: f32 = 0.16;
const MAX_FIRST_WIDTH_SHARE: f32 = 0.03;
/// The most a waveform bar may grow, shrink, or move in a frame while one wave turns into the
/// next.
const MAX_BAR_STEP: f32 = 3.0;

fn with_text(state: BarState, message: &str, width: f32) -> Props {
    Props {
        message: message.into(),
        text_width: width,
        ..Props::new(state)
    }
}

/// Every look the bar can take, by name, with line widths close to the real font.
fn looks() -> Vec<(&'static str, Props)> {
    let transcribing = Props {
        work_ms: 300,
        ..Props::new(BarState::Transcribing)
    };
    // A new stage blends from what the wave showed, as the live bar starts it.
    let cleaning = Props {
        stage: Stage::Cleaning,
        from: Some(working::mix_at(Stage::Transcribing, None, 300)),
        ..transcribing.clone()
    };
    let preparing = Props {
        stage: Stage::Preparing,
        text_width: 128.0,
        ..transcribing.clone()
    };
    let reading = Props {
        stage: Stage::Speaking,
        hover: true,
        ..transcribing.clone()
    };
    let cancelled = with_text(BarState::Cancelled, "Cancelled", 57.0);
    vec![
        ("idle", Props::new(BarState::Idle)),
        ("listening", Props::new(BarState::Listening)),
        ("transcribing", transcribing),
        ("cleaning", cleaning),
        ("preparing", preparing),
        ("reading", reading),
        ("pasted", with_text(BarState::Result, "Pasted", 0.0)),
        ("copied", with_text(BarState::Result, "Copied", 41.0)),
        ("undo", with_text(BarState::Undo, "Pasted", 0.0)),
        ("cancelled", cancelled.clone()),
        (
            "cancelled, pointer on Recover",
            Props {
                hover: true,
                ..cancelled
            },
        ),
        (
            "failed",
            with_text(BarState::Error, "No speech heard", 93.0),
        ),
        (
            "learn",
            with_text(BarState::Learn, "Add “Zorvanta”?", 102.0),
        ),
    ]
}

fn wave_for(props: &Props) -> Vec<f32> {
    if props.state == BarState::Listening {
        vec![0.7; view::WAVE_BARS]
    } else {
        Vec::new()
    }
}

/// Runs `frames` frames of 16 ms from `from_ms` toward `props` and returns each drawn frame.
fn run(
    motion: &mut Motion,
    from_ms: u64,
    frames: u64,
    props: &Props,
    shown: bool,
    mode: Mode,
) -> Vec<(u64, Props)> {
    (1..=frames)
        .map(|n| {
            let now = from_ms + n * FRAME_MS;
            let drawn = motion.frame(now, props.clone(), shown, &wave_for(props), mode);
            (now, drawn)
        })
        .collect()
}

/// A motion that shows `props`, settled.
fn settled(props: &Props, mode: Mode) -> (Motion, u64) {
    let mut motion = Motion::default();
    let frames = run(&mut motion, 0, 60, props, true, mode);
    assert!(motion.is_settled(), "settled");
    (motion, frames.last().unwrap().0)
}

fn width(props: &Props) -> f32 {
    props.frame.unwrap().0
}

/// The parts the frame draws.
fn parts(props: &Props) -> Layers {
    props.layers.clone().unwrap_or_else(|| view::at_rest(props))
}

/// The opacity of `middle` in the frame: 0 when it has no part in it.
fn opacity(layers: &Layers, middle: &Middle) -> f32 {
    layers
        .middles
        .iter()
        .find(|layer| layer.middle == *middle)
        .map_or(0.0, |layer| layer.alpha)
}

#[test]
fn a_new_bar_comes_out_of_a_blur_at_its_size_in_180_ms() {
    let listening = Props::new(BarState::Listening);
    let mut motion = Motion::default();
    let first = motion.frame(0, listening.clone(), true, &[], Mode::Full);
    assert_eq!(first.presence, 0.0, "the first frame of a new bar is clear");
    assert_eq!(
        width(&first),
        view::LISTENING_SIZE.0,
        "no growing out of a circle"
    );
    assert_eq!(first.blur, HAZE);
    let mut last = first;
    for (now, frame) in run(&mut motion, 0, 12, &listening, true, Mode::Full) {
        assert!(frame.presence >= last.presence && frame.presence <= 1.0);
        assert!(frame.presence - last.presence <= MAX_PRESENCE_STEP, "{now}");
        assert!(frame.blur <= last.blur && last.blur - frame.blur <= MAX_BLUR_STEP);
        assert_eq!(width(&frame), view::LISTENING_SIZE.0);
        last = frame;
        let sharp = (last.presence, last.blur) == (1.0, 0.0);
        assert_eq!(sharp, now >= 180, "after {now} ms");
    }
    assert!(motion.is_settled());
}

#[test]
fn a_bar_that_goes_blurs_away_in_place_in_140_ms_and_never_shows_again_once_clear() {
    for (name, props) in looks() {
        let (mut motion, now) = settled(&props, Mode::Full);
        let frames = run(&mut motion, now, 20, &props, false, Mode::Full);
        let (mut last, mut blur) = (1.0, 0.0);
        let mut clear_at = None;
        for (at, frame) in &frames {
            assert!(frame.presence <= last, "{name}: the fade goes back at {at}");
            assert!(
                last - frame.presence <= MAX_PRESENCE_STEP,
                "{name} at {at}: {last} to {}",
                frame.presence
            );
            assert_eq!(
                frame.frame,
                Some(view::size_of(&props)),
                "{name}: the window keeps its size"
            );
            assert!(frame.blur >= blur && frame.blur - blur <= MAX_BLUR_STEP);
            blur = frame.blur;
            if let Some(clear) = clear_at {
                assert_eq!(
                    frame.presence, 0.0,
                    "{name}: drawn again at {at} after {clear}"
                );
            } else if frame.presence == 0.0 {
                clear_at = Some(*at);
            }
            last = frame.presence;
        }
        let clear = clear_at.expect("it fades out to nothing");
        // The first frame that shows nothing after 140 ms.
        assert_eq!(clear - now, 9 * FRAME_MS, "{name}");
        assert!(motion.is_gone());
        assert_eq!(blur, HAZE);
    }
}

#[test]
fn the_fade_turns_back_without_a_jump_when_the_bar_is_wanted_again() {
    let pasted = with_text(BarState::Result, "Pasted", 0.0);
    let listening = Props::new(BarState::Listening);
    let (mut motion, now) = settled(&pasted, Mode::Full);
    let going = run(&mut motion, now, 4, &pasted, false, Mode::Full);
    let (at, half) = going.last().unwrap().clone();
    assert!(half.presence > 0.0 && half.presence < 1.0);
    let back = run(&mut motion, at, 12, &listening, true, Mode::Full);
    let (mut last, mut blur) = (half.presence, half.blur);
    for (_, frame) in &back {
        assert!((frame.presence - last).abs() <= MAX_PRESENCE_STEP);
        assert!(frame.presence >= last && frame.blur <= blur);
        (last, blur) = (frame.presence, frame.blur);
    }
    assert_eq!((last, blur), (1.0, 0.0));
}

#[test]
fn a_fade_that_turns_around_starts_from_what_shows() {
    for n in 0..=20 {
        let value = n as f32 / 20.0;
        assert!((smooth(smooth_at(value)) - value).abs() < 1e-3, "{value}");
    }
}

/// Two frames in a row: no part of the pill may jump between them.
fn no_jump(name: &str, last: &Props, frame: &Props) {
    let (a, b) = (parts(last), parts(frame));
    for (side, a, b) in [("left", &a.left, &b.left), ("right", &a.right, &b.right)] {
        assert!(
            (a.alpha - b.alpha).abs() <= MAX_FADE_STEP,
            "{name}: the {side} circle goes from {} to {}",
            a.alpha,
            b.alpha
        );
        // A circle that nobody sees may change its size and its color at once.
        if a.alpha > 0.0 && b.alpha > 0.0 {
            assert!(
                (a.scale - b.scale).abs() <= MAX_SCALE_STEP,
                "{name}: {side}"
            );
            for (x, y) in [
                (a.fill.r, b.fill.r),
                (a.fill.g, b.fill.g),
                (a.fill.b, b.fill.b),
            ] {
                assert!((x - y).abs() <= 0.08, "{name}: the {side} fill jumps");
            }
        }
    }
    for layer in a.middles.iter().chain(&b.middles) {
        // The wave that folds into the tick is the same bars in the first frame.
        let folds = |layers: &Layers| {
            layers
                .middles
                .iter()
                .any(|layer| matches!(layer.middle, Middle::Tick(_)) && layer.bars.is_some())
        };
        if folds(&b) && matches!(layer.middle, Middle::Wave | Middle::Tick(_)) {
            continue;
        }
        let step = (opacity(&a, &layer.middle) - opacity(&b, &layer.middle)).abs();
        assert!(
            step <= MAX_FADE_STEP,
            "{name}: {:?} changes by {step}",
            layer.middle
        );
    }
}

/// Every change from one look to another, frame by frame at 60 frames a second.
#[test]
fn no_change_between_two_looks_jumps_in_size_opacity_scale_or_wave() {
    for (from_name, from) in looks() {
        for (to_name, to) in looks() {
            if from_name == to_name {
                continue;
            }
            let name = format!("{from_name} -> {to_name}");
            let (mut motion, now) = settled(&from, Mode::Full);
            let before = motion.frame(now + 1, from.clone(), true, &wave_for(&from), Mode::Full);
            let frames = run(&mut motion, now + 1, 50, &to, true, Mode::Full);
            let (w0, w1) = (width(&before), view::size_of(&to).0);
            let change = (w1 - w0).abs();
            let mut last = before;
            for (index, (at, frame)) in frames.iter().enumerate() {
                let step = (width(frame) - width(&last)).abs();
                let share = if index == 0 {
                    MAX_FIRST_WIDTH_SHARE
                } else {
                    MAX_WIDTH_SHARE
                };
                assert!(
                    step <= change * share + 0.01,
                    "{name}: the width moves {step} at {at} (frame {index}, {} to {})",
                    width(&last),
                    width(frame)
                );
                let (lo, hi) = (w0.min(w1) - 0.01, w0.max(w1) + 0.01);
                assert!((lo..=hi).contains(&width(frame)), "{name}: overshoot");
                no_jump(&format!("{name} at {at}"), &last, frame);
                if let (Some(a), Some(b)) = (view::drawn_wave(&last), view::drawn_wave(frame))
                    && view::look(&last).middle == Middle::Wave
                    && view::look(frame).middle == Middle::Wave
                {
                    for (a, b) in a.iter().zip(&b) {
                        assert!(
                            (a.height - b.height).abs() <= MAX_BAR_STEP,
                            "{name}: a wave bar jumps at {at}: {a:?} {b:?}"
                        );
                        assert!((a.alpha - b.alpha).abs() <= MAX_FADE_STEP, "{name}");
                    }
                }
                last = frame.clone();
            }
            assert!(motion.is_settled(), "{name}: still moving after 800 ms");
            assert_eq!(width(&last), w1, "{name}: lands on the new size");
            assert_eq!(last.layers, None, "{name}: every part is in its place");
        }
    }
}

/// A new state in the middle of a change goes on from what shows.
#[test]
fn a_change_that_is_cut_short_goes_on_from_where_it_is() {
    let listening = Props::new(BarState::Listening);
    let transcribing = Props::new(BarState::Transcribing);
    let failed = with_text(BarState::Error, "No speech heard", 93.0);
    let (mut motion, mut now) = settled(&listening, Mode::Full);
    let mut last = motion.frame(
        now + 1,
        listening.clone(),
        true,
        &wave_for(&listening),
        Mode::Full,
    );
    for props in [&transcribing, &failed, &listening, &failed, &transcribing] {
        for (at, frame) in run(&mut motion, now + 1, 7, props, true, Mode::Full) {
            no_jump(&format!("cut short at {at}"), &last, &frame);
            last = frame;
            now = at;
        }
    }
    run(&mut motion, now, 60, &transcribing, true, Mode::Full);
    assert!(motion.is_settled());
}

#[test]
fn a_listening_wave_turns_into_the_processing_wave_where_it_stands() {
    let listening = Props::new(BarState::Listening);
    let transcribing = Props::new(BarState::Transcribing);
    let (mut motion, now) = settled(&listening, Mode::Full);
    let last = motion.frame(
        now + 1,
        listening.clone(),
        true,
        &wave_for(&listening),
        Mode::Full,
    );
    let listened = view::drawn_wave(&last).unwrap();
    let first = motion.frame(now + 2, transcribing.clone(), true, &[], Mode::Full);
    let (from, done) = first.morph.clone().expect("the wave turns");
    assert_eq!(from, listened, "it starts from the bars as they stood");
    assert!(done < 0.01);
    assert_eq!(
        view::drawn_wave(&first).unwrap(),
        listened,
        "no pop on the first frame"
    );
    let circles = parts(&first);
    assert!(
        circles.left.alpha > 0.9 && circles.right.alpha > 0.9,
        "the circles fade out around the wave"
    );
    let frames = run(&mut motion, now + 2, 30, &transcribing, true, Mode::Full);
    assert!(frames.iter().any(|(_, frame)| frame.morph.is_some()));
    assert!(frames.last().unwrap().1.morph.is_none(), "the turn ends");
}

/// The everyday end: the wave that worked becomes the tick, and nothing fades.
#[test]
fn the_wave_folds_into_the_tick() {
    let transcribing = Props::new(BarState::Transcribing);
    let pasted = with_text(BarState::Undo, "Pasted", 0.0);
    let (mut motion, now) = settled(&transcribing, Mode::Full);
    let last = motion.frame(now + 1, transcribing.clone(), true, &[], Mode::Full);
    let worked = view::drawn_wave(&last).unwrap();
    let frames = run(&mut motion, now + 1, 50, &pasted, true, Mode::Full);
    let first = parts(&frames[0].1).middles;
    assert_eq!(first.len(), 1, "the tick takes the place of the wave");
    assert_eq!(first[0].middle, Middle::Tick(None));
    assert_eq!(first[0].alpha, 1.0);
    assert_eq!(first[0].bars.as_ref(), Some(&worked));
    let mut done = 0.0;
    for (at, frame) in &frames {
        assert_eq!(width(frame), view::LISTENING_SIZE.0, "the pill holds still");
        let tick = parts(frame).middles.pop().unwrap().done;
        assert!(tick >= done && tick - done < 0.04, "{at}: {done} to {tick}");
        done = tick;
    }
    assert_eq!(done, 1.0);
    // From a pill with words there is no wave to fold, so the tick draws itself.
    let failed = with_text(BarState::Error, "No speech heard", 93.0);
    let (mut motion, now) = settled(&failed, Mode::Full);
    let (_, frame) = run(&mut motion, now, 1, &pasted, true, Mode::Full).remove(0);
    let tick = parts(&frame).middles.pop().unwrap();
    assert_eq!((tick.bars, tick.alpha), (None, 0.0));
}

/// Recover and the clock stand in the same place: the circle stays, its mark and color change.
#[test]
fn a_circle_that_both_looks_have_never_leaves() {
    let listening = Props::new(BarState::Listening);
    let failed = with_text(BarState::Error, "No speech heard", 93.0);
    let (mut motion, now) = settled(&listening, Mode::Full);
    let mut both = false;
    for (at, frame) in run(&mut motion, now, 40, &failed, true, Mode::Full) {
        let parts = parts(&frame);
        assert_eq!(parts.left.alpha, 1.0, "the cross at {at}");
        assert_eq!(parts.left.glyphs.len(), 1, "the same cross at {at}");
        assert_eq!((parts.right.alpha, parts.right.scale), (1.0, 1.0), "{at}");
        both |= parts.right.glyphs.len() == 2;
    }
    assert!(both, "the marks trade places");
}

#[test]
fn a_move_takes_380_ms_and_starts_softly() {
    assert_eq!(MOVE_MS, 380.0);
    assert_eq!((calm(0.0), calm(1.0)), (0.0, 1.0));
    assert!(calm(0.05) < 0.03, "a soft start: {}", calm(0.05));
    assert!(calm(0.6) > 0.9, "a long, calm end: {}", calm(0.6));
    let mut last = 0.0;
    for n in 1..=100 {
        let now = calm(n as f32 / 100.0);
        assert!(now >= last && now <= 1.0);
        last = now;
    }
    let failed = with_text(BarState::Error, "No speech heard", 93.0);
    let (mut motion, now) = settled(&Props::new(BarState::Transcribing), Mode::Full);
    let goal = view::size_of(&failed).0;
    for (at, frame) in run(&mut motion, now, 30, &failed, true, Mode::Full) {
        // The first frame starts the move, so it ends one frame later.
        assert_eq!(width(&frame) == goal, at - now - FRAME_MS >= 380, "{at}");
    }
}

#[test]
fn reduce_motion_only_crossfades_and_changes_the_size_while_the_pill_is_empty() {
    let seen = |props: &Props| {
        let parts = parts(props);
        parts
            .middles
            .iter()
            .map(|layer| layer.alpha)
            .chain([parts.left.alpha, parts.right.alpha])
            .fold(0.0, f32::max)
    };
    for (from_name, from) in looks() {
        for (to_name, to) in looks() {
            if from_name == to_name {
                continue;
            }
            let (mut motion, now) = settled(&from, Mode::Crossfade);
            let mut last = motion.frame(now + 1, from.clone(), true, &[], Mode::Crossfade);
            for (at, frame) in run(&mut motion, now + 1, 30, &to, true, Mode::Crossfade) {
                assert_eq!(frame.blur, 0.0);
                assert!(frame.morph.is_none());
                let parts = parts(&frame);
                assert!(
                    parts.left.scale == 1.0 && parts.right.scale == 1.0,
                    "{from_name} -> {to_name}: a circle grows at {at}"
                );
                assert!(parts.middles.iter().all(|layer| layer.done == 1.0));
                if width(&frame) != width(&last) {
                    assert!(
                        seen(&frame) < 0.05 && seen(&last) < 0.1,
                        "{from_name} -> {to_name}: resized with content at {at}"
                    );
                }
                last = frame;
            }
            assert_eq!(width(&last), view::size_of(&to).0);
            assert!(motion.is_settled(), "{from_name} -> {to_name}");
        }
    }
    let pasted = with_text(BarState::Result, "Pasted", 0.0);
    let (mut motion, now) = settled(&pasted, Mode::Crossfade);
    let mut last = 1.0;
    for (at, frame) in run(&mut motion, now, 9, &pasted, false, Mode::Crossfade) {
        assert!(frame.presence < last, "it fades out: {at}");
        assert_eq!(frame.blur, 0.0, "and never blurs");
        last = frame.presence;
    }
    assert!(motion.is_gone());
}

#[test]
fn the_waveform_rises_fast_and_falls_slow() {
    let listening = Props::new(BarState::Listening);
    let mut motion = Motion::default();
    for n in 0..8 {
        motion.frame(n * FRAME_MS, listening.clone(), true, &[1.0], Mode::Full);
    }
    let up = motion.wave[0];
    assert!(up > 0.7, "rose to {up}");
    for n in 8..16 {
        motion.frame(n * FRAME_MS, listening.clone(), true, &[0.0], Mode::Full);
    }
    let down = motion.wave[0];
    assert!(down > 0.4 && down < up, "fell to {down}");
}

#[test]
fn a_stall_lands_on_the_new_look_and_instant_mode_jumps_to_the_goal() {
    let failed = with_text(BarState::Error, "No speech heard", 93.0);
    let (mut motion, now) = settled(&Props::new(BarState::Listening), Mode::Full);
    motion.frame(now + 1, failed.clone(), true, &[], Mode::Full);
    let after = motion.frame(now + 10_000, failed.clone(), true, &[], Mode::Full);
    assert_eq!(after.frame, Some(view::size_of(&failed)));
    assert_eq!(after.layers, None);

    let mut instant = Motion::default();
    let drawn = instant.frame(0, failed.clone(), true, &[], Mode::Instant);
    assert_eq!(drawn.frame, Some(view::size_of(&failed)));
    assert_eq!((drawn.presence, drawn.layers), (1.0, None));
    assert!(instant.is_settled());
    let gone = instant.frame(16, failed, false, &[], Mode::Instant);
    assert_eq!(gone.presence, 0.0);
    assert!(instant.is_gone());
}
