use super::*;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext as _, Bounds, Pixels, TestAppContext, WindowBounds, WindowOptions};

#[test]
fn progress_sweeps_across_the_wave_from_the_left() {
    let fills = |progress| std::array::from_fn(|i| bar_fill(i, WAVE_BARS, progress));
    for progress in [None, Some(-0.1), Some(0.0)] {
        assert_eq!(fills(progress), [0.0; WAVE_BARS]);
    }
    assert_eq!(
        fills(Some(0.5)),
        [1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
    for progress in [1.0, 1.1] {
        assert_eq!(fills(Some(progress)), [1.0; WAVE_BARS]);
    }
}

#[test]
fn only_filled_bars_gain_blue_and_opacity() {
    let primary = Hsla::from(rgb(color::TEXT_PRIMARY));
    let blue = Hsla::from(rgb(crate::theme::dark::ACCENT >> 8));
    assert_eq!(bar_tone(0.0, 0.3), primary.opacity(0.3));
    assert_eq!(bar_tone(1.0, 0.3), blue);
    assert_eq!(bar_tone(0.5, 0.3).a, 0.825);
    assert_eq!(bar_tone(0.5, 0.9).a, 0.9);
}

/// A look with a line of `width` points.
fn line(state: BarState, message: &str, width: f32) -> Props {
    Props {
        message: message.into(),
        text_width: width,
        ..Props::new(state)
    }
}

#[test]
fn every_pill_fits_its_content_with_fixed_insets() {
    assert_eq!(HEIGHT, 28.0);
    assert_eq!(IDLE_SIZE, (67.0, 22.0));
    assert_eq!(ROUND_END, 4.0 + 20.0 + 8.0);
    assert_eq!(size::INSET, 12.0);
    assert_eq!(size_of(&Props::new(BarState::Idle)), IDLE_SIZE);
    assert_eq!(size_of(&Props::new(BarState::Listening)), (118.0, HEIGHT));
    assert_eq!(
        size_of(&Props::new(BarState::Transcribing)),
        (118.0, HEIGHT)
    );
    let preparing = Props {
        stage: Stage::Preparing,
        text_width: 128.4,
        ..Props::new(BarState::Transcribing)
    };
    assert_eq!(
        size_of(&preparing).0,
        (ROUND_END + working::width() + 8.0 + 128.4_f32 + 12.0).ceil(),
        "the cross, the wave, and the line"
    );
    // Both ends have their circle, so no pill is narrower than the listening one.
    for state in [BarState::Error, BarState::Blocked, BarState::Cancelled] {
        assert_eq!(
            size_of(&line(state, "Cancelled", 57.6)).0,
            122.0,
            "{state:?}"
        );
        assert_eq!(size_of(&line(state, "Short", 20.0)), LISTENING_SIZE);
    }
    for state in [BarState::Result, BarState::Undo] {
        assert_eq!(size_of(&line(state, "Pasted", 0.0)), LISTENING_SIZE);
    }
    let history = Props {
        open_history: true,
        ..line(BarState::Error, "No speech heard", 92.2)
    };
    assert_eq!(size_of(&history).0, (2.0 * ROUND_END + 92.2_f32).ceil());
}

#[test]
fn a_long_line_stops_at_the_widest_pill() {
    let props = line(BarState::Blocked, &"x".repeat(200), 1_200.0);
    assert_eq!(size_of(&props), (MAX_WIDTH, HEIGHT));
    assert_eq!(MAX_WIDTH, 366.0);
    assert_eq!(
        line_room(&props),
        MAX_WIDTH - 2.0 * ROUND_END,
        "the line truncates there"
    );
}

#[test]
fn the_room_fits_every_line_the_pill_can_show_so_a_hover_never_resizes_it() {
    assert!(line(BarState::Undo, "Pasted", 0.0).lines().is_empty());
    let cancelled = line(BarState::Cancelled, CANCELLED_TEXT, 0.0);
    assert_eq!(cancelled.lines(), [CANCELLED_TEXT, RECOVER_LABEL]);
    let history = line(BarState::Error, "No speech heard", 0.0);
    assert_eq!(history.lines(), ["No speech heard", HISTORY_LABEL]);
    assert!(Props::new(BarState::Listening).lines().is_empty());
}

#[test]
fn the_listening_pill_fits_the_cross_the_wave_and_the_tick() {
    let inner = 2.0 * ROUND_END + working::width();
    assert!(inner <= LISTENING_SIZE.0, "{inner}");
    assert_eq!(
        HEIGHT - ROUND_BUTTON,
        2.0 * size::BUTTON_INSET,
        "4 pt on all sides"
    );
}

#[test]
fn the_three_bars_at_each_end_stand_lower_and_the_middle_ones_do_not() {
    let factors: Vec<f32> = (0..WAVE_BARS).map(|bar| pinch(bar, WAVE_BARS)).collect();
    assert_eq!(
        factors,
        [0.70, 0.85, 0.95, 1.0, 1.0, 1.0, 1.0, 1.0, 0.95, 0.85, 0.70]
    );
    assert_eq!(pinch(0, working::BEADS), 0.70);
    assert_eq!(pinch(working::BEADS - 1, working::BEADS), 0.70);
    assert_eq!(pinch(working::BEADS / 2, working::BEADS), 1.0);
}

#[test]
fn the_newest_level_is_in_the_middle_and_older_ones_spread_out() {
    let mut meter = vec![0.0; 32];
    meter[31] = 1.0;
    meter[30] = 0.5;
    let goal = wave_goal(&meter);
    assert_eq!(goal.len(), WAVE_BARS);
    let center = WAVE_BARS / 2;
    assert_eq!(goal[center], 1.0);
    assert_eq!(goal[center - 1], goal[center + 1]);
    assert!(goal[center - 1] > 0.4 && goal[center - 1] < 0.5);
    assert_eq!(goal[0], 0.0);
    assert_eq!(wave_goal(&[]), vec![0.0; WAVE_BARS]);
}

#[test]
fn the_processing_wave_fits_the_listening_pill_and_only_the_model_wait_has_text() {
    assert!(working::width() + 2.0 * size::INSET <= LISTENING_SIZE.0);
    let mut props = Props::new(BarState::Transcribing);
    assert_eq!(size_of(&props), LISTENING_SIZE);
    assert_eq!(props.working_text(), "Transcribing");
    props.stage = Stage::Preparing;
    assert_eq!(props.lines(), ["Preparing the AI model"]);
    assert_eq!(props.working_text(), "Preparing the AI model");
}

/// Every state the bar can draw, by name.
fn drawn_states() -> Vec<(&'static str, Props)> {
    let with = |state: BarState, message: &str, open_history: bool, hover: bool| Props {
        message: message.into(),
        open_history,
        hover,
        ..Props::new(state)
    };
    let mut listening = Props::new(BarState::Listening);
    listening.levels = vec![0.6; WAVE_BARS];
    let mut preparing = Props::new(BarState::Transcribing);
    preparing.stage = Stage::Preparing;
    preparing.still = true;
    let mut transcribing = Props::new(BarState::Transcribing);
    transcribing.still = true;
    vec![
        ("listening", listening),
        ("transcribing", transcribing),
        ("preparing", preparing),
        ("pasted", with(BarState::Result, "Pasted", false, false)),
        ("copied", with(BarState::Result, "Copied", false, false)),
        ("undo", with(BarState::Undo, "Pasted", false, false)),
        (
            "cancelled",
            with(BarState::Cancelled, CANCELLED_TEXT, false, false),
        ),
        (
            "cancelled hover",
            with(BarState::Cancelled, CANCELLED_TEXT, false, true),
        ),
        (
            "error history",
            with(BarState::Error, "No speech heard", true, false),
        ),
        (
            "error history hover",
            with(BarState::Error, "No speech heard", true, true),
        ),
        (
            "blocked history",
            with(
                BarState::Blocked,
                "Secure field. Text not pasted",
                true,
                false,
            ),
        ),
        (
            "error plain",
            with(BarState::Error, "Speech model not ready", false, false),
        ),
        (
            "blocked long",
            with(BarState::Blocked, &"Long notice ".repeat(40), false, false),
        ),
    ]
}

struct Drawn {
    window: gpui_kit::AnyWindowHandle,
}

impl Drawn {
    fn open(cx: &mut TestAppContext, props: Props) -> Self {
        cx.update(gpui_kit::init);
        let (window, _) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        gpui_kit::Point::default(),
                        gpui_kit::size(px(400.0), px(60.0)),
                    ))),
                    ..Default::default()
                },
                cx,
                move |_, cx| cx.new(|_| Preview(props)),
            )
            .expect("open test window")
        });
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        Self { window }
    }

    /// Left, right, top, and bottom of element `id`, in points.
    fn edges(&self, cx: &mut TestAppContext, id: &str) -> Option<(f32, f32, f32, f32)> {
        let id = SharedString::from(format!("flowbar.{id}"));
        cx.update_window(self.window, move |_, window, _| {
            window.try_find(id).map(|found| {
                let bounds: Bounds<Pixels> = found.bounds();
                (
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.x + bounds.size.width),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.origin.y + bounds.size.height),
                )
            })
        })
        .unwrap()
    }
}

#[gpui_kit::test]
fn the_middle_sits_between_the_circles_or_in_the_whole_pill(cx: &mut TestAppContext) {
    for (name, props) in drawn_states() {
        let drawn = Drawn::open(cx, props);
        let bar = drawn.edges(cx, "bar").expect("the pill");
        let left = ["cancel", "close"]
            .iter()
            .find_map(|id| drawn.edges(cx, id));
        let right = ["finish", "undo", "recover", "open-history"]
            .iter()
            .find_map(|id| drawn.edges(cx, id));
        for (l, r, t, b) in [left, right].into_iter().flatten() {
            assert_eq!(
                (l - bar.0).min(bar.1 - r),
                size::BUTTON_INSET,
                "{name}: side inset"
            );
            assert_eq!(t - bar.2, size::BUTTON_INSET, "{name}: top inset");
            assert_eq!(bar.3 - b, size::BUTTON_INSET, "{name}: bottom inset");
        }
        let line = drawn.edges(cx, "status");
        let wave = drawn.edges(cx, "wave");
        let (start, stop) = match (wave, line) {
            (Some(wave), Some(line)) => (wave.0.min(line.0), wave.1.max(line.1)),
            (Some(only), None) | (None, Some(only)) => (only.0, only.1),
            (None, None) => panic!("{name}: nothing drawn"),
        };
        if name == "preparing" {
            // The line of a wait fills the right end, so it has the inset of a text there.
            assert_eq!(start - left.expect("the cross").1, space::SM);
            assert!((0.0..1.0).contains(&(bar.1 - stop - size::INSET)), "{name}");
            continue;
        }
        assert_eq!(left.is_some(), right.is_some(), "{name}: one circle only");
        let (from, to) = (left.map_or(bar.0, |l| l.1), right.map_or(bar.1, |r| r.0));
        let (before, after) = (start - from, to - stop);
        assert!(
            (before - after).abs() <= 0.5,
            "{name}: {before} pt on the left, {after} pt on the right"
        );
        assert!(before >= space::SM - 0.01, "{name}: {before} pt beside it");
    }
}

/// The names of the circles of a state: left, then right.
fn circles(props: &Props) -> (Option<&'static str>, Option<&'static str>) {
    let look = look(props);
    (
        look.left.map(|round| round.name().0),
        look.right.map(|round| round.name().0),
    )
}

#[test]
fn every_state_has_a_way_to_close_it_and_one_thing_to_do() {
    use hushpen_core::meeting::App;
    let of = |state| circles(&Props::new(state));
    let close = Some("close");
    assert_eq!(of(BarState::Idle), (None, None));
    assert_eq!(of(BarState::Transcribing), (None, None));
    assert_eq!(of(BarState::Listening), (Some("cancel"), Some("finish")));
    assert_eq!(of(BarState::Result), (close, Some("open-history")));
    assert_eq!(of(BarState::Undo), (close, Some("undo")));
    assert_eq!(of(BarState::Cancelled), (close, Some("recover")));
    assert_eq!(of(BarState::Error), (close, Some("open-history")));
    assert_eq!(of(BarState::Blocked), (close, Some("open-history")));
    assert_eq!(of(BarState::Learn), (close, Some("learn-add")));
    assert_eq!(of(BarState::Learned), (close, Some("learn-undo")));
    let answer = Some("ask-answer");
    for ask in [Ask::NoteSaved, Ask::KeepNote, Ask::NoteKept] {
        assert_eq!(of(BarState::Ask(ask)), (close, answer), "{ask:?}");
    }
    for ask in [Ask::Record(App::Zoom), Ask::StillRecording] {
        assert_eq!(
            of(BarState::Ask(ask)),
            (Some("ask-dismiss"), answer),
            "{ask:?}"
        );
    }
    // Nothing beside a running recording may look like a way to throw it away.
    let recording = Ask::Recording {
        seconds: 247,
        tell: false,
    };
    assert_eq!(of(BarState::Ask(recording)), (Some("mark"), answer));
}

#[test]
fn a_dictation_that_went_in_shows_a_tick_and_everything_else_says_what_happened() {
    for state in [BarState::Result, BarState::Undo] {
        let pasted = line(state, "Pasted", 0.0);
        assert_eq!(look(&pasted).middle, Middle::Tick(None));
        // Nothing went into the app, so the person has to know.
        let copied = line(state, "Copied", 41.0);
        let word = Some(("Copied".to_owned(), 41.0));
        assert_eq!(look(&copied).middle, Middle::Tick(word));
        assert_eq!(copied.lines(), ["Copied"]);
        assert_eq!(
            size_of(&copied).0,
            (2.0 * ROUND_END + TICK_WIDTH + TICK_GAP + 41.0).ceil()
        );
    }
    for (state, tone) in [
        (BarState::Error, color::STATUS_ERROR),
        (BarState::Blocked, color::STATUS_WARNING),
        (BarState::Cancelled, color::TEXT_PRIMARY),
        (BarState::Learned, color::STATUS_SUCCESS),
    ] {
        let props = line(state, "What happened", 0.0);
        let Middle::Words {
            text, tone: drawn, ..
        } = look(&props).middle
        else {
            panic!("{state:?} has no words");
        };
        assert_eq!((text.as_str(), drawn), ("What happened", tone));
        let hovered = Props {
            hover: true,
            ..props
        };
        let Middle::Words {
            text, tone: drawn, ..
        } = look(&hovered).middle
        else {
            panic!("{state:?} has no words");
        };
        assert_eq!(Some(text.as_str()), hovered.hover_text());
        assert_eq!(drawn, color::TEXT_PRIMARY);
    }
}

/// A clock that counts stays where it is; a new line comes in for the old one.
#[test]
fn only_the_clock_of_a_recording_changes_its_words_in_place() {
    let middle = |state, message: &str| look(&line(state, message, 0.0)).middle;
    let recording = |seconds| {
        let ask = Ask::Recording {
            seconds,
            tell: false,
        };
        middle(BarState::Ask(ask), &ask.text())
    };
    assert!(recording(7).stays(&recording(8)));
    let failed = |text| middle(BarState::Error, text);
    assert!(!failed("No speech heard").stays(&failed("Transcription failed")));
}

#[test]
fn the_bars_run_together_before_the_tick_grows_out_of_them() {
    assert_eq!(fold(0.0, true), (0.0, 0.0));
    let (folded, drawn) = fold(0.5, true);
    assert!(folded == 1.0 && drawn > 0.0 && drawn < 1.0);
    assert_eq!(fold(1.0, true), (1.0, 1.0));
    assert_eq!(
        fold(0.0, false),
        (1.0, 0.0),
        "with no wave it draws at once"
    );
    let at = gpui_kit::Point::default();
    assert!(tick_path(at, 0.0).is_none());
    assert!(tick_path(at, 0.3).is_some() && tick_path(at, 1.0).is_some());
}

#[gpui_kit::test]
fn the_circles_say_what_they_do_and_the_tick_says_what_happened(cx: &mut TestAppContext) {
    let found = |cx: &mut TestAppContext, drawn: &Drawn, id: &'static str| {
        let found = cx
            .update_window(drawn.window, |_, window, _| window.try_find(id))
            .unwrap()
            .expect(id);
        (found.role(), found.label().map(str::to_owned))
    };
    let undo = Drawn::open(cx, line(BarState::Undo, "Pasted", 0.0));
    let button = |label: &str| (Some(Role::Button), Some(label.to_owned()));
    assert_eq!(found(cx, &undo, "flowbar.close"), button("Close"));
    assert_eq!(found(cx, &undo, "flowbar.undo"), button(UNDO_LABEL));
    assert_eq!(
        found(cx, &undo, "flowbar.status"),
        (Some(Role::Status), Some("Pasted".to_owned()))
    );
    let cancelled = Drawn::open(cx, line(BarState::Cancelled, CANCELLED_TEXT, 57.0));
    assert_eq!(
        found(cx, &cancelled, "flowbar.recover"),
        button(RECOVER_LABEL)
    );
}

#[gpui_kit::test]
fn the_processing_wave_stands_where_the_listening_wave_stood(cx: &mut TestAppContext) {
    let mut listening = Props::new(BarState::Listening);
    listening.levels = vec![0.6; WAVE_BARS];
    let listened = Drawn::open(cx, listening).edges(cx, "wave").unwrap();
    let mut transcribing = Props::new(BarState::Transcribing);
    transcribing.still = true;
    let processed = Drawn::open(cx, transcribing).edges(cx, "wave").unwrap();
    assert_eq!(listened.0, processed.0);
    assert_eq!(listened.1, processed.1);
}

#[gpui_kit::test]
fn the_reading_pill_under_the_pointer_shows_stop_where_finish_stands(cx: &mut TestAppContext) {
    let mut listening = Props::new(BarState::Listening);
    listening.levels = vec![0.6; WAVE_BARS];
    let listened = Drawn::open(cx, listening);
    let (finish, listened_wave) = (
        listened.edges(cx, "finish").unwrap(),
        listened.edges(cx, "wave").unwrap(),
    );
    let mut reading = Props::new(BarState::Transcribing);
    reading.stage = Stage::Speaking;
    reading.still = true;
    assert_eq!(
        Drawn::open(cx, reading.clone()).edges(cx, "stop-reading"),
        None
    );

    reading.hover = true;
    let hovered = Drawn::open(cx, reading);
    assert_eq!(hovered.edges(cx, "stop-reading"), Some(finish));
    assert_eq!(
        hovered.edges(cx, "wave"),
        Some(listened_wave),
        "the wave stays"
    );
    let stop = cx
        .update_window(hovered.window, |_, window, _| {
            window.try_find("flowbar.stop-reading")
        })
        .unwrap()
        .unwrap();
    assert_eq!(stop.role(), Some(Role::Button));
    assert_eq!(stop.label(), Some("Stop reading"));
}

#[gpui_kit::test]
fn the_wait_for_the_voice_offers_stop_and_keeps_its_size_and_wave(cx: &mut TestAppContext) {
    let mut starting = Props {
        stage: Stage::Starting,
        still: true,
        ..line(BarState::Transcribing, STARTING_TEXT, 0.0)
    };
    // As wide as the font draws it, like the app: the wave stands beside the real line.
    cx.update(gpui_kit::init);
    cx.update(|cx| measure_in(&mut starting, cx));
    let hover = Props {
        hover: true,
        ..starting.clone()
    };
    assert_eq!(size_of(&starting), size_of(&hover));
    let rest = Drawn::open(cx, starting);
    let hovered = Drawn::open(cx, hover);
    assert!(rest.edges(cx, "stop-reading").is_some(), "a wait can end");
    assert_eq!(
        hovered.edges(cx, "stop-reading"),
        rest.edges(cx, "stop-reading")
    );
    assert_eq!(hovered.edges(cx, "wave"), rest.edges(cx, "wave"));

    // Before the line shows, the wait looks and stops like the reading itself.
    let early = Props {
        stage: Stage::Starting,
        still: true,
        hover: true,
        ..Props::new(BarState::Transcribing)
    };
    assert!(Drawn::open(cx, early).edges(cx, "stop-reading").is_some());
}

#[test]
fn a_turning_wave_starts_from_the_old_bars_and_ends_on_the_new_ones() {
    let mut listening = Props::new(BarState::Listening);
    listening.levels = vec![0.9; WAVE_BARS];
    let from = drawn_wave(&listening).unwrap();
    let mut turning = Props::new(BarState::Transcribing);
    turning.still = true;
    let to = drawn_wave(&turning).unwrap();
    turning.morph = Some((from.clone(), 0.0));
    assert_eq!(drawn_wave(&turning).unwrap(), from);
    turning.morph = Some((from, 1.0));
    assert_eq!(drawn_wave(&turning).unwrap(), to);
}

/// Every wave bar stays centred on the pill's middle line on every frame: the bars only grow
/// and shrink. A float of the whole wave or a lift of one bar read as the pill moving up and
/// down, so any move of a bar's centre fails here.
#[test]
fn the_wave_never_moves_up_or_down() {
    let mut looks = Vec::new();
    for stage in [
        Stage::Transcribing,
        Stage::Cleaning,
        Stage::Preparing,
        Stage::Starting,
    ] {
        looks.extend((0..400).map(|frame| Props {
            stage,
            stage_ms: frame * 16,
            work_ms: frame * 16,
            ..Props::new(BarState::Transcribing)
        }));
    }
    looks.extend((0..400).map(|frame| {
        Props {
            levels: (0..WAVE_BARS)
                .map(|bar| ((frame + bar as u64 * 7) % 23) as f32 / 22.0)
                .collect(),
            ..Props::new(BarState::Listening)
        }
    }));
    for props in &looks {
        let wave = drawn_wave(props).unwrap();
        for (_, y, _, h) in bar_rects(&wave) {
            let centre = y + h / 2.0;
            assert!(
                (centre - HEIGHT / 2.0).abs() < 1e-4,
                "{:?} {:?}: a bar's centre sits at {centre}, not on the middle line",
                props.state,
                props.stage
            );
        }
    }
}
