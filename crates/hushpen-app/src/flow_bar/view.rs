//! What the flow bar draws. [`Props`] holds everything a frame needs, so the pixel tests draw
//! each state from plain data and the live bar builds the same props from the pipeline.
//!
//! The wave is the answer. While all is well the pill shows no words: the wave folds into a
//! green tick. Text that was copied and not pasted has the word beside the tick, since the person
//! has to paste it. Other words come only when something needs the person. Then a cross closes the pill at
//! the left, one round button acts at the right, and the words take the color of what happened.
//! [`look`] says which parts a state has, and [`super::motion`] moves one look into the next.

use super::FlowBar;
use super::working::{self, BEAD_GAP, BEAD_WIDTH, Bead, Mix, Stage};
use crate::assets::pill as icon;
use crate::hook;
use crate::theme::hud::{BODY_SM, color, radius, size};
use crate::theme::{Appearance, FONT_FAMILY, StyledType, space};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Corners, Div, Entity, FillOptions, FontWeight,
    Hsla, InteractiveElement, IntoElement, Length, MouseButton, ParentElement, PathBuilder,
    PathStyle, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, TextRun, Window,
    WindowTextSystem, canvas, div, font, point, px, relative, rgb, svg,
};
pub use hushpen_core::flow_bar::CANCELLED_TEXT;
use hushpen_core::flow_bar::{Ask, BarState, bar_heights, result_text};

const HEIGHT: f32 = 28.0;
pub(super) const AGENT_LISTENING: &str = "Agent listening";
pub const IDLE_SIZE: (f32, f32) = (67.0, 22.0);
/// Cancel, the waveform, and finish. Every pill but the idle one is at least this wide, so most
/// changes keep the size.
pub const LISTENING_SIZE: (f32, f32) = (118.0, HEIGHT);
/// The widest pill. A longer line truncates.
pub const MAX_WIDTH: f32 = 366.0;
/// One end of a pill with circles: the edge, the circle, and the gap to the line.
pub const ROUND_END: f32 = size::BUTTON_INSET + ROUND_BUTTON + space::SM;

/// The bars of the listening waveform. The processing wave has the same bars in the same
/// places, so one turns into the other where it stands.
pub const WAVE_BARS: usize = 11;
const IDLE_BARS: usize = 9;
const WAVE_REST: f32 = 3.0;
const WAVE_MAX: f32 = 18.0;
const BAR_WIDTH: f32 = 2.0;
const _: () = assert!(working::BEADS == WAVE_BARS && BEAD_WIDTH == BAR_WIDTH);
const _: () = assert!(BEAD_GAP == BAR_WIDTH);
const ROUND_BUTTON: f32 = 20.0;
/// A quiet listening bar: the muted text color is the primary one at this opacity on the pill.
const QUIET: f32 = (0xA8 - 0x1F) as f32 / (0xEE - 0x1F) as f32;
/// How much lower the first, second, and third bar from each end of a wave stand, so the wave
/// tapers into the round ends.
const PINCH: [f32; 3] = [0.70, 0.85, 0.95];
/// The big tick in the middle: its box, its line in the units of a 24 px icon, and its corners.
const TICK_SIZE: f32 = 18.0;
const TICK_LINE: f32 = 2.6;
const TICK: [(f32, f32); 3] = [(4.0, 12.5), (9.0, 17.5), (20.0, 6.5)];
/// How wide the drawn tick is, and the gap to a word beside it.
const TICK_WIDTH: f32 = (TICK[2].0 - TICK[0].0) * TICK_SIZE / 24.0;
const TICK_GAP: f32 = 6.0;
/// The height of the bars once they have run together into one dot.
const FOLDED: f32 = 2.6;
pub const UNDO_LABEL: &str = "Undo paste";
/// What the pill of a word that was just added says while the pointer is on its button.
pub const UNDO_HOVER: &str = "Undo";
pub const HISTORY_LABEL: &str = "Open history";
pub const RECOVER_LABEL: &str = "Recover";
/// What the pill asking to learn a word says while the pointer is on its Add button.
pub const LEARN_LABEL: &str = "Add to Dictionary";
/// What the pill says while a shortcut reading waits for its first sound.
pub const STARTING_TEXT: &str = "Preparing the voice";

/// One bar of a waveform on one frame: its height and its opacity. Every bar is centred on the
/// pill's middle line, so the wave never moves up or down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveBar {
    pub height: f32,
    pub alpha: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Props {
    /// The appearance of the app, which picks the fill of the pill.
    pub appearance: Appearance,
    pub state: BarState,
    /// The height of each waveform bar, 0 to 1. Only the listening state draws them.
    pub levels: Vec<f32>,
    /// What the processing pill waits for, and what the wave showed when it began.
    pub stage: Stage,
    pub from: Option<Mix>,
    /// How long the stage and the whole processing have run: the stage picks the look, the
    /// whole processing moves it.
    pub stage_ms: u64,
    pub work_ms: u64,
    pub progress: Option<f32>,
    /// Reduce Motion: the wave is one still frame.
    pub still: bool,
    /// The text of the result, undo, cancelled, error, and blocked states.
    pub message: String,
    /// The failure has a row in History, which the clock opens.
    pub open_history: bool,
    /// The pointer is on the round button at the right: the words name what it does, because
    /// the pop-up is too small for a tooltip.
    pub hover: bool,
    /// The width of the widest line the pill can show, from [`measure`].
    pub text_width: f32,
    /// The listening session streams its words: the pill is wide from its first frame, so it
    /// keeps one size while the words change.
    pub live: bool,
    /// The window size on this frame while the bar moves; `None` is the size of the state.
    pub frame: Option<(f32, f32)>,
    /// The opacity of the whole bar: 0 is gone, 1 is fully shown.
    pub presence: f32,
    /// The blur of the pill while it comes and goes, in points: 0 is sharp.
    pub blur: f32,
    /// The window may be larger than the pill, for the soft edge of a blurred one. Without it
    /// the edge stays sharp and only what stands in the pill blurs.
    pub room: bool,
    /// The parts of the pill on this frame while they move; `None` is the look at rest.
    pub layers: Option<Layers>,
    /// The waveform the wave turns from, and how far it is (0 to 1).
    pub morph: Option<(Vec<WaveBar>, f32)>,
}

impl Props {
    pub fn new(state: BarState) -> Self {
        Self {
            appearance: Appearance::Light,
            state,
            levels: Vec::new(),
            stage: Stage::Transcribing,
            from: None,
            stage_ms: 0,
            work_ms: 0,
            progress: None,
            still: false,
            message: String::new(),
            open_history: false,
            hover: false,
            text_width: 0.0,
            live: false,
            frame: None,
            presence: 1.0,
            blur: 0.0,
            room: true,
            layers: None,
            morph: None,
        }
    }

    /// A bar that is gone: nothing of it draws, so a window kept for the next dictation holds
    /// a clear frame.
    pub fn gone() -> Self {
        Self {
            presence: 0.0,
            ..Self::new(BarState::Idle)
        }
    }

    pub fn preparing(&self) -> bool {
        self.stage == Stage::Preparing || !self.message.is_empty()
    }

    /// The pill shows a shortcut reading, which the pointer can stop.
    pub fn reading(&self) -> bool {
        self.state == BarState::Transcribing
            && matches!(self.stage, Stage::Starting | Stage::Speaking)
    }

    /// What the processing pill says: only the wait for a model shows its text, the others
    /// are the label of the pill.
    pub fn working_text(&self) -> &str {
        if !self.message.is_empty() {
            &self.message
        } else if self.preparing() {
            "Preparing the AI model"
        } else if self.stage == Stage::Starting {
            STARTING_TEXT
        } else if self.stage == Stage::Speaking {
            "Reading aloud"
        } else {
            "Transcribing"
        }
    }

    /// The words are on the clipboard and in no app, which the pill has to say.
    fn only_copied(&self) -> bool {
        self.message == result_text(true)
    }

    /// What the button at the right does, for the states whose words name it.
    fn hover_text(&self) -> Option<&'static str> {
        match self.state {
            BarState::Learned => Some(UNDO_HOVER),
            BarState::Learn => Some(LEARN_LABEL),
            BarState::Ask(ask) => Some(ask.button()),
            BarState::Cancelled => Some(RECOVER_LABEL),
            BarState::Error | BarState::Blocked => Some(HISTORY_LABEL),
            _ => None,
        }
    }

    /// The lines the pill can show: the room for the line is as wide as the widest, so the
    /// pill keeps its size when the pointer changes the line.
    pub fn lines(&self) -> Vec<&str> {
        match self.state {
            BarState::Listening if !self.message.is_empty() => vec![&self.message],
            BarState::Transcribing if self.preparing() => vec![self.working_text()],
            BarState::Result | BarState::Undo if self.only_copied() => vec![&self.message],
            BarState::Idle
            | BarState::Listening
            | BarState::Transcribing
            | BarState::Result
            | BarState::Undo => Vec::new(),
            _ => std::iter::once(self.message.as_str())
                .chain(self.hover_text())
                .collect(),
        }
    }

    /// The levels with one entry for every waveform bar: missing bars rest.
    fn levels_padded(&self) -> Vec<f32> {
        let mut levels = self.levels.clone();
        levels.resize(WAVE_BARS, 0.0);
        levels
    }
}

/// What stands in the middle of the pill.
#[derive(Debug, Clone, PartialEq)]
pub enum Middle {
    Idle,
    /// The listening or the processing wave, which are one wave.
    Wave,
    /// The wave of a wait with its line beside it.
    Busy(String),
    /// The newest words of a dictation that shows them.
    Live(String),
    /// All is well. The word beside it and how wide it is, for a text that was only copied.
    Tick(Option<(String, f32)>),
    Words {
        text: String,
        tone: u32,
        /// The state the words belong to, and whether they name the button under the pointer.
        of: &'static str,
        over: bool,
    },
}

impl Middle {
    /// Both are one thing that stays where it is, though its words may change: a clock that
    /// counts must not fade every second.
    pub fn stays(&self, next: &Middle) -> bool {
        match (self, next) {
            (
                Middle::Words { text, of, over, .. },
                Middle::Words {
                    text: next_text,
                    of: next_of,
                    over: next_over,
                    ..
                },
            ) => {
                of == next_of
                    && over == next_over
                    && (text == next_text || *of == Ask::RECORDING_KEY)
            }
            // With a word beside it the tick stands in another place.
            (Middle::Tick(word), Middle::Tick(next_word)) => word.is_some() == next_word.is_some(),
            _ => std::mem::discriminant(self) == std::mem::discriminant(next),
        }
    }
}

/// How a circle looks: its fill, its mark, and the color of the mark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub fill: u32,
    pub icon: &'static str,
    pub tone: u32,
}

/// The parts of a pill at rest. A round button stands at both ends or at neither, except beside
/// a wait, whose line fills the right end, and beside a reading, whose wave stays in the middle.
pub struct Look {
    left: Option<Round>,
    pub middle: Middle,
    right: Option<Round>,
}

impl Look {
    pub fn left_face(&self) -> Option<Face> {
        self.left.map(Round::face)
    }

    pub fn right_face(&self) -> Option<Face> {
        self.right.map(Round::face)
    }
}

pub fn look(props: &Props) -> Look {
    let words = |tone: u32| match props.hover_text().filter(|_| props.hover) {
        Some(text) => Middle::Words {
            text: text.to_owned(),
            tone: color::TEXT_PRIMARY,
            of: props.state.key(),
            over: true,
        },
        None => Middle::Words {
            text: props.message.clone(),
            tone,
            of: match props.state {
                BarState::Ask(Ask::Recording { tell: true, .. }) => "meeting-tell",
                state => state.key(),
            },
            over: false,
        },
    };
    let tick = || {
        let word = props
            .only_copied()
            .then(|| (props.message.clone(), props.text_width));
        Middle::Tick(word)
    };
    let (left, middle, right) = match props.state {
        BarState::Idle => (None, Middle::Idle, None),
        BarState::Listening => (
            Some(Round::Cancel),
            if props.message.is_empty() {
                Middle::Wave
            } else {
                Middle::Live(props.message.clone())
            },
            Some(Round::Finish),
        ),
        BarState::Transcribing if props.preparing() => (
            Some(if props.reading() {
                Round::EndWait
            } else {
                Round::Cancel
            }),
            Middle::Busy(props.working_text().to_owned()),
            None,
        ),
        BarState::Transcribing => (
            None,
            Middle::Wave,
            (props.reading() && props.hover).then_some(Round::Stop),
        ),
        BarState::Result => (Some(Round::Close), tick(), Some(Round::History)),
        BarState::Undo => (Some(Round::Close), tick(), Some(Round::Undo)),
        BarState::Cancelled => (
            Some(Round::Close),
            words(color::TEXT_PRIMARY),
            Some(Round::Recover),
        ),
        BarState::Learn => (
            Some(Round::Close),
            words(color::TEXT_PRIMARY),
            Some(Round::Add),
        ),
        BarState::Learned => (
            Some(Round::Close),
            words(color::STATUS_SUCCESS),
            Some(Round::UndoAdd),
        ),
        BarState::Ask(ask) => (
            Some(match ask {
                // A cross beside a running recording would read as "throw it away".
                Ask::Recording { .. } => Round::Recording,
                ask if ask.dismiss().is_some() => Round::Dismiss(ask),
                _ => Round::Close,
            }),
            words(match ask {
                Ask::NoteSaved | Ask::NoteKept => color::STATUS_SUCCESS,
                Ask::Recording { .. } => color::STATUS_ERROR,
                _ => color::TEXT_PRIMARY,
            }),
            Some(Round::Answer(ask)),
        ),
        BarState::Error => (
            Some(Round::Close),
            words(color::STATUS_ERROR),
            Some(Round::History),
        ),
        BarState::Blocked => (
            Some(Round::Close),
            words(color::STATUS_WARNING),
            Some(Round::History),
        ),
    };
    Look {
        left,
        middle,
        right,
    }
}

/// One mark in a circle on one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub icon: &'static str,
    pub tone: u32,
    pub alpha: f32,
    pub scale: f32,
}

/// One circle on one frame. Marks that trade places are both in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Circle {
    pub alpha: f32,
    pub scale: f32,
    pub fill: Rgba,
    pub glyphs: Vec<Glyph>,
}

impl Circle {
    fn at_rest(face: Option<Face>) -> Self {
        Self {
            alpha: if face.is_some() { 1.0 } else { 0.0 },
            scale: 1.0,
            fill: rgb(face.map_or(color::ROUND_CANCEL, |face| face.fill)),
            glyphs: face
                .map(|face| Glyph {
                    icon: face.icon,
                    tone: face.tone,
                    alpha: 1.0,
                    scale: 1.0,
                })
                .into_iter()
                .collect(),
        }
    }
}

/// The middle of one look on one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub middle: Middle,
    pub alpha: f32,
    /// How wide its line may be: a wider one truncates.
    pub room: f32,
    /// The bars of a wave that is on its way out, or the ones the tick folds from.
    pub bars: Option<Vec<WaveBar>>,
    /// How far the tick is.
    pub done: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layers {
    pub left: Circle,
    pub right: Circle,
    /// The middle that comes is the last one; the ones before it go.
    pub middles: Vec<Layer>,
}

/// The parts of the look at rest.
pub fn at_rest(props: &Props) -> Layers {
    let look = look(props);
    Layers {
        left: Circle::at_rest(look.left_face()),
        right: Circle::at_rest(look.right_face()),
        middles: vec![Layer {
            room: line_room(props),
            middle: look.middle,
            alpha: 1.0,
            bars: None,
            done: 1.0,
        }],
    }
}

/// Sets `text_width` from the font the pill draws its line in.
pub fn measure(props: &mut Props, text: &WindowTextSystem) {
    let font = gpui_kit::Font {
        weight: FontWeight(BODY_SM.weight),
        ..font(FONT_FAMILY)
    };
    props.text_width = props
        .lines()
        .into_iter()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let run = TextRun {
                len: line.len(),
                font: font.clone(),
                color: gpui_kit::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            f32::from(text.layout_line(line, px(BODY_SM.size), &[run], None).width)
        })
        .fold(0.0, f32::max);
}

/// [`measure`] without a window, for a frame that is sized before its window opens.
pub fn measure_in(props: &mut Props, cx: &App) {
    measure(props, &WindowTextSystem::new(cx.text_system().clone()));
}

/// The cross, the wave, and the gap of a wait, before its line.
fn busy_lead() -> f32 {
    ROUND_END + working::width() + space::SM
}

/// The size the bar settles at for these props.
pub fn size_of(props: &Props) -> (f32, f32) {
    let line = props.text_width;
    let width = match look(props).middle {
        Middle::Idle => return IDLE_SIZE,
        // Never from the words: they change on every partial, and the pill must not.
        _ if props.live && props.state == BarState::Listening => MAX_WIDTH,
        Middle::Live(ref label) if label == AGENT_LISTENING => 2.0 * ROUND_END + line,
        Middle::Wave | Middle::Tick(None) | Middle::Live(_) => 0.0,
        Middle::Tick(Some(_)) => 2.0 * ROUND_END + TICK_WIDTH + TICK_GAP + line,
        Middle::Busy(_) => busy_lead() + line + size::INSET,
        Middle::Words { .. } => 2.0 * ROUND_END + line,
    };
    (width.ceil().clamp(LISTENING_SIZE.0, MAX_WIDTH), HEIGHT)
}

/// How wide the line may be in the settled pill: wider lines truncate.
pub fn line_room(props: &Props) -> f32 {
    let (width, _) = size_of(props);
    let ends = match look(props).middle {
        Middle::Busy(_) => busy_lead() + size::INSET,
        _ => 2.0 * ROUND_END,
    };
    (width - ends).max(0.0)
}

/// How much of its height bar `index` of `count` keeps: the three bars nearest each end stand
/// a little lower.
pub fn pinch(index: usize, count: usize) -> f32 {
    let from_end = index.min(count.saturating_sub(index + 1));
    PINCH.get(from_end).copied().unwrap_or(1.0)
}

/// Where each waveform bar wants to be, from the meter (oldest value first). The newest level
/// is in the middle and older ones spread out to both sides, so a word ripples outward.
pub fn wave_goal(meter: &[f32]) -> Vec<f32> {
    let center = WAVE_BARS / 2;
    (0..WAVE_BARS)
        .map(|bar| {
            let age = bar.abs_diff(center);
            let level = meter
                .len()
                .checked_sub(age + 1)
                .map_or(0.0, |index| meter[index]);
            // The outer bars are a little shorter, which gives the wave its round shape.
            level.clamp(0.0, 1.0) * (1.0 - 0.07 * age as f32)
        })
        .collect()
}

/// The waveform of the look on its own, before any turn from another one.
fn own_wave(props: &Props) -> Option<Vec<WaveBar>> {
    match props.state {
        BarState::Listening => {
            let heights = bar_heights(&props.levels_padded(), WAVE_REST, WAVE_MAX);
            let count = heights.len();
            Some(
                heights
                    .into_iter()
                    .enumerate()
                    .map(|(index, height)| WaveBar {
                        height: (height * pinch(index, count)).max(BAR_WIDTH),
                        // The half point above rest blends the two, so a bar never blinks.
                        alpha: QUIET + (1.0 - QUIET) * ((height - WAVE_REST) / 0.5).clamp(0.0, 1.0),
                    })
                    .collect(),
            )
        }
        BarState::Transcribing => {
            let beads = if props.still {
                working::still(props.stage)
            } else {
                working::beads(props.stage, props.from, props.stage_ms, props.work_ms)
            };
            Some(bead_bars(beads))
        }
        _ => None,
    }
}

/// The processing wave as bars, lower at both ends.
fn bead_bars(beads: Vec<Bead>) -> Vec<WaveBar> {
    let count = beads.len();
    beads
        .into_iter()
        .enumerate()
        .map(|(index, bead)| WaveBar {
            height: (bead.height * pinch(index, count)).max(BEAD_WIDTH),
            alpha: bead.glow,
        })
        .collect()
}

/// The breathing wave of the pill for a wait in a window, in the color `tone`: `ms` into the
/// wait, or one still frame with `None` (Reduce Motion).
pub fn waiting_wave(ms: Option<u64>, tone: Hsla) -> impl IntoElement {
    let bars = bead_bars(match ms {
        Some(ms) => working::beads(Stage::Starting, None, ms, ms),
        None => working::still(Stage::Starting),
    });
    canvas(
        |_, _, _| (),
        move |area, _, window, _| {
            paint_bars(area.origin, &bars, window, |_, alpha| tone.opacity(alpha));
        },
    )
    .flex_none()
    .w(px(working::width()))
    .h(px(HEIGHT))
}

/// The waveform as this frame draws it, partway through a turn from another one.
pub fn drawn_wave(props: &Props) -> Option<Vec<WaveBar>> {
    let own = own_wave(props)?;
    let Some((from, done)) = props.morph.as_ref().filter(|(_, done)| *done < 1.0) else {
        return Some(own);
    };
    let mix = |a: f32, b: f32| a + (b - a) * done;
    Some(
        own.iter()
            .enumerate()
            .map(|(index, to)| {
                let from = from.get(index).copied().unwrap_or(*to);
                WaveBar {
                    height: mix(from.height, to.height),
                    alpha: mix(from.alpha, to.alpha),
                }
            })
            .collect(),
    )
}

/// The whole bar. `bar` is the live entity the controls call; the pixel tests pass `None`.
pub fn content(
    props: &Props,
    bar: Option<&Entity<FlowBar>>,
    composited: bool,
) -> impl IntoElement + use<> {
    let (width, height) = props.frame.unwrap_or_else(|| size_of(props));
    let blur = props.blur;
    let label: SharedString = match props.state {
        BarState::Idle => "Start dictation".into(),
        BarState::Listening if props.message == AGENT_LISTENING => {
            "Agent listening. Finish answer".into()
        }
        BarState::Listening => "Stop dictation".into(),
        BarState::Transcribing => props.working_text().into(),
        _ if props.message.is_empty() => props.state.key().into(),
        _ => props.message.clone().into(),
    };
    let mut pill = div()
        .id(hook::id("flowbar", "bar"))
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .w(px(width))
        .h(px(height))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .opacity(props.presence)
        .font_family(FONT_FAMILY)
        .border(px(0.5))
        .cursor_pointer();
    let (surface, edge) = if props.appearance.is_dark() {
        (rgb(color::DARK_SURFACE), rgb(color::DARK_EDGE))
    } else {
        (rgb(color::SURFACE_ELEVATED), rgb(color::BAR_EDGE))
    };
    pill = if margin(props) > 0.0 {
        pill.shadow(soft_fill(surface, blur))
            .border_color(edge.alpha(ink(blur).0))
    } else {
        pill.overflow_hidden().bg(surface).border_color(edge)
    };
    // Without a compositor pill corners would render black, so the bar is a rectangle.
    pill = if composited {
        pill.rounded(px(radius::FULL))
    } else {
        pill.rounded_none()
    };
    if let Some(bar) = bar {
        // The bar tells a click from a drag itself, from the pointer on the screen: a pop-up
        // that moves under the pointer cannot rely on the positions it is sent.
        let (down, up, up_outside) = (bar.clone(), bar.clone(), bar.clone());
        pill = pill
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                down.update(cx, |bar, cx| bar.press(window, cx));
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                up.update(cx, |bar, cx| bar.release(cx));
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                up_outside.update(cx, |bar, cx| bar.release(cx));
            });
        if props.reading() {
            let hovered = bar.clone();
            pill = pill.on_hover(move |inside: &bool, _: &mut Window, cx: &mut App| {
                hovered.update(cx, |bar, cx| bar.hover_button(*inside, cx));
            });
        }
    }
    let look = look(props);
    let layers = props.layers.clone().unwrap_or_else(|| at_rest(props));
    let last = layers.middles.len().saturating_sub(1);
    // Every part has its place from the ends or the middle of the pill, so the parts of two
    // looks can stand in it at once while its size changes.
    let row = div()
        .relative()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .children(
            layers
                .middles
                .iter()
                .enumerate()
                .map(|(index, layer)| middle(props, layer, index == last)),
        )
        .children(
            circle(&layers.left, look.left, bar, blur)
                .map(|circle| place(height).left(px(size::BUTTON_INSET)).child(circle)),
        )
        .children(
            circle(&layers.right, look.right, bar, blur)
                .map(|circle| place(height).right(px(size::BUTTON_INSET)).child(circle)),
        );
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(pill.child(row))
}

/// The room a blurred pill needs around it in its window: none once it is sharp.
pub fn margin(props: &Props) -> f32 {
    if props.room && props.blur > 0.0 {
        2.0 * crate::motion::HAZE
    } else {
        0.0
    }
}

/// A fill with blurred edges. GPUI cannot blur what it drew, but it draws the shadow of a round
/// shape with a true blur, and a shadow in the color of the shape is the blurred shape.
fn soft_fill(color: impl Into<Hsla>, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// How many faint copies make a small blur of the words and the marks.
const COPIES: usize = 24;
/// The height of the soft shape a line of words blurs into, and how much of it is ink.
const SOFT_WORDS: (f32, f32) = (8.0, 0.42);

/// How much of the words and the marks each way to draw them has at this blur: as they are, as
/// faint [`copies`], and as the soft shape they blur into. Together always 1.
fn ink(blur: f32) -> (f32, f32, f32) {
    let sharp = (1.0 - blur / 1.5).max(0.0);
    let far = ((blur - 2.0) / 2.0).clamp(0.0, 1.0);
    (sharp, (1.0 - sharp) * (1.0 - far), far)
}

/// Where the faint copies lie: dense in the middle and thin outside, as a blur spreads, and each
/// turned by the golden angle from the last, so no two lines of a letter fall on each other.
fn copies(blur: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..COPIES).map(move |index| {
        let share = (index as f32 + 0.5) / COPIES as f32;
        let (sin, cos) = (index as f32 * 2.399_963).sin_cos();
        let far = blur * (-2.0 * (1.0 - share).ln()).sqrt();
        (far * cos, far * sin)
    })
}

/// Words or a mark at this blur; at rest `draw` alone. Copies of fine lines only hide each other
/// in a small blur, so a larger one is the `soft` shape. `room` is the width a copy can take.
fn hazed(blur: f32, room: f32, soft: impl FnOnce() -> Div, draw: impl Fn() -> Div) -> Div {
    if blur <= 0.0 {
        return draw();
    }
    let (sharp, near, far) = ink(blur);
    let count = if near > 0.0 { COPIES } else { 0 };
    let copies = copies(blur).take(count).map(|(x, y)| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(room))
            .flex()
            .opacity(near / COPIES as f32)
            .child(draw())
    });
    div()
        .relative()
        .flex_none()
        .flex()
        .child(soft().opacity(far))
        .child(div().flex().opacity(sharp).child(draw()))
        .children(copies)
}

/// The soft shape of a [`hazed`] part, in its middle: `ink` is how much of the shape its lines
/// cover.
fn smear(color: Rgba, width: impl Into<Length>, (height, ink): (f32, f32), blur: f32) -> Div {
    let shape = div()
        .w(width.into())
        .h(px(height))
        .flex_none()
        .rounded(px(radius::FULL))
        .shadow(soft_fill(color.alpha(ink), blur));
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(shape)
}

/// The 20 pt place of a circle at one end, on the middle line of a pill `height` high.
fn place(height: f32) -> Div {
    div().absolute().top(px((height - ROUND_BUTTON) / 2.0))
}

/// The middle of one look. Only the one that stays has ids: the one that goes is a picture.
fn middle(props: &Props, layer: &Layer, stays: bool) -> Div {
    let blur = props.blur;
    let mut area = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .opacity(layer.alpha);
    if blur <= 0.0 {
        area = area.overflow_hidden();
    }
    let bars = || {
        layer
            .bars
            .clone()
            .or_else(|| drawn_wave(props))
            .unwrap_or_default()
    };
    let progress = (props.state == BarState::Transcribing)
        .then_some(props.progress)
        .flatten();
    match &layer.middle {
        Middle::Idle => area
            .gap(px(BAR_WIDTH))
            .children((0..IDLE_BARS).map(|_| idle_bar(blur))),
        Middle::Wave => area.child(wave(bars(), progress, stays, blur)),
        Middle::Busy(text) => {
            let words = line(text, color::TEXT_PRIMARY, layer.room, blur);
            area.justify_start()
                .pl(px(ROUND_END))
                .gap(px(space::SM))
                .child(wave(bars(), progress, stays, blur))
                .child(named(words, text, stays))
        }
        Middle::Live(text) => {
            let words = words(color::TEXT_PRIMARY, layer.room, blur, || {
                line_look(text, color::TEXT_PRIMARY, layer.room).text_ellipsis_start()
            });
            area.px(px(ROUND_END)).child(named(words, text, stays))
        }
        Middle::Tick(word) => area.child(tick(&props.message, word.clone(), layer, stays, blur)),
        Middle::Words { text, tone, .. } => {
            let words = line(text, *tone, layer.room, blur);
            area.px(px(ROUND_END)).child(named(words, text, stays))
        }
    }
}

fn line_look(text: &str, tone: u32, room: f32) -> Div {
    div()
        .flex_none()
        .max_w(px(room))
        .truncate()
        .text_token(BODY_SM)
        .text_color(rgb(tone))
        .child(text.to_owned())
}

/// The line, never wider than `room`: a longer one truncates.
fn line(text: &str, tone: u32, room: f32, blur: f32) -> Div {
    words(tone, room, blur, || line_look(text, tone, room))
}

/// A line of words at this blur, as `look` draws it.
fn words(tone: u32, room: f32, blur: f32, look: impl Fn() -> Div) -> Div {
    let soft = || smear(rgb(tone), relative(1.0), SOFT_WORDS, blur);
    hazed(blur, room, soft, look)
}

/// The words as the status of the pill, unless they are on their way out.
fn named(line: Div, text: &str, stays: bool) -> AnyElement {
    if !stays {
        return line.into_any_element();
    }
    line.id(hook::id("flowbar", "status"))
        .test_support()
        .role(Role::Status)
        .aria_label(text.to_owned())
        .into_any_element()
}

fn bar_fill(index: usize, count: usize, progress: Option<f32>) -> f32 {
    let pos = progress.unwrap_or_default().clamp(0.0, 1.0) * count as f32;
    (pos - index as f32).clamp(0.0, 1.0)
}

fn bar_tone(fill: f32, alpha: f32) -> Hsla {
    let primary = rgb(color::TEXT_PRIMARY);
    if fill == 0.0 {
        return Hsla::from(primary).opacity(alpha);
    }
    let blue = rgb(crate::theme::dark::ACCENT >> 8);
    let alpha = alpha.max(0.65 + 0.35 * fill).clamp(0.0, 1.0);
    Hsla::from(primary.blend(blue.alpha(fill))).opacity(alpha)
}

/// The waveform: the listening level meter or the processing wave, or one turning into the
/// other.
fn wave(bars: Vec<WaveBar>, progress: Option<f32>, stays: bool, blur: f32) -> AnyElement {
    let (sharp, ..) = ink(blur);
    let area = div().flex_none().w(px(working::width())).h(px(HEIGHT));
    // Paths, not divs: GPUI snaps every div and quad to whole device pixels, so a bar's height
    // change moved its ends in 1 px hops that shook the pill.
    let area = area.child(
        canvas(
            |_, _, _| (),
            move |area, _, window, _| {
                let count = bars.len();
                let tone = |index, alpha| bar_tone(bar_fill(index, count, progress), alpha);
                if sharp > 0.0 {
                    paint_bars(area.origin, &bars, window, |index, alpha| {
                        tone(index, alpha).opacity(sharp)
                    });
                }
                if sharp < 1.0 {
                    paint_soft_bars(area.origin, &bars, blur, window, |index, alpha| {
                        tone(index, alpha).opacity(1.0 - sharp)
                    });
                }
            },
        )
        .size_full(),
    );
    if !stays {
        return area.into_any_element();
    }
    area.id(hook::id("flowbar", "wave"))
        .test_support()
        .into_any_element()
}

/// Paints each bar of a wave from `origin`, in the color `tone` gives for its place and opacity.
fn paint_bars(
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    bars: &[WaveBar],
    window: &mut Window,
    tone: impl Fn(usize, f32) -> Hsla,
) {
    for (index, rect) in bar_rects(bars).into_iter().enumerate() {
        if let Some(path) = rounded_bar(origin, rect) {
            window.paint_path(path, tone(index, bars[index].alpha));
        }
    }
}

/// The same bars with blurred edges, each as a [`soft_fill`].
fn paint_soft_bars(
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    bars: &[WaveBar],
    blur: f32,
    window: &mut Window,
    tone: impl Fn(usize, f32) -> Hsla,
) {
    for (index, (x, y, width, height)) in bar_rects(bars).into_iter().enumerate() {
        let bounds = Bounds {
            origin: point(origin.x + px(x), origin.y + px(y)),
            size: gpui_kit::size(px(width), px(height)),
        };
        let fill = soft_fill(tone(index, bars[index].alpha), blur);
        window.paint_drop_shadows(bounds, Corners::all(px(width / 2.0)), &fill);
    }
}

/// Each bar's box in the wave, `(x, y, width, height)` in points from its top left, as the old
/// centered flex row placed them but at sub-pixel positions: nothing here is rounded.
pub fn bar_rects(bars: &[WaveBar]) -> Vec<(f32, f32, f32, f32)> {
    let count = bars.len() as f32;
    let row = count * BAR_WIDTH + (count - 1.0).max(0.0) * BAR_WIDTH;
    let left = (working::width() - row) / 2.0;
    bars.iter()
        .enumerate()
        .map(|(index, bar)| {
            let x = left + index as f32 * 2.0 * BAR_WIDTH;
            let y = (HEIGHT - bar.height) / 2.0;
            (x, y, BAR_WIDTH, bar.height)
        })
        .collect()
}

/// A bar with fully round ends, at `origin` plus `rect`.
fn rounded_bar(
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    (x, y, width, height): (f32, f32, f32, f32),
) -> Option<gpui_kit::Path<gpui_kit::Pixels>> {
    let r = (width / 2.0).min(height / 2.0);
    let mut path = PathBuilder::fill();
    let middle = x + width / 2.0;
    round_line(
        &mut path,
        origin,
        (middle, y + r),
        (middle, y + height - r),
        r,
    );
    path.build().ok()
}

/// Adds a line from `a` to `b` with round ends of the radius `r` to `path`.
fn round_line(
    path: &mut PathBuilder,
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    a: (f32, f32),
    b: (f32, f32),
    r: f32,
) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx.hypot(dy);
    let (dx, dy) = if long > 0.0 {
        (dx / long, dy / long)
    } else {
        (0.0, 1.0)
    };
    // To the side of the line.
    let (sx, sy) = (-dy * r, dx * r);
    let at = |(x, y): (f32, f32)| point(origin.x + px(x), origin.y + px(y));
    let round = point(px(r), px(r));
    path.move_to(at((a.0 + sx, a.1 + sy)));
    path.line_to(at((b.0 + sx, b.1 + sy)));
    path.arc_to(round, px(0.0), false, false, at((b.0 - sx, b.1 - sy)));
    path.line_to(at((a.0 - sx, a.1 - sy)));
    path.arc_to(round, px(0.0), false, false, at((a.0 + sx, a.1 + sy)));
    path.close();
}

/// How far the bars have run together, and how much of the tick is drawn, `done` of the way.
/// Without bars the tick draws itself from the start.
pub fn fold(done: f32, from_bars: bool) -> (f32, f32) {
    if from_bars {
        (
            super::motion::smooth(done / 0.5),
            super::motion::calm((done - 0.4) / 0.6),
        )
    } else {
        (1.0, super::motion::calm(done))
    }
}

/// The answer: the bars run together into one dot, and the tick grows out of it. Its label says
/// "Pasted" or "Copied". With a `word` the dot moves to the left as it forms, and the word comes
/// beside the tick, so the two stand in the middle together.
fn tick(
    said: &str,
    word: Option<(String, f32)>,
    layer: &Layer,
    stays: bool,
    blur: f32,
) -> AnyElement {
    let bars = layer.bars.clone();
    let (folded, drawn) = fold(layer.done, bars.is_some());
    let aside = word
        .as_ref()
        .map_or(0.0, |(_, width)| (TICK_GAP + width) / 2.0);
    let word = word.map(|(text, width)| {
        div()
            .absolute()
            .top_0()
            .left(px((working::width() + TICK_WIDTH) / 2.0 - aside + TICK_GAP))
            .h(px(HEIGHT))
            .flex()
            .items_center()
            .opacity(drawn)
            // One point more than measured, so rounding never cuts the word.
            .child(line(&text, color::TEXT_PRIMARY, width.ceil() + 1.0, blur))
    });
    let green = rgb(color::STATUS_SUCCESS);
    let place = || div().flex_none().w(px(working::width())).h(px(HEIGHT));
    let mark = || {
        let bars = bars.clone();
        place().child(
            canvas(
                |_, _, _| (),
                move |area, _, window, _| {
                    let mut origin = area.origin;
                    origin.x -= px(aside * folded);
                    if let Some(bars) = bars.filter(|_| folded < 0.97) {
                        paint_fold(origin, &bars, folded, window);
                    }
                    if let Some(path) = tick_path(origin, drawn) {
                        window.paint_path(path, green);
                    }
                },
            )
            .size_full(),
        )
    };
    let soft = || {
        let (height, ink) = SOFT_WORDS;
        smear(green, px(TICK_WIDTH), (height, ink * drawn), blur).left(px(-aside * folded))
    };
    let area = place()
        .relative()
        .child(hazed(blur, working::width(), soft, mark))
        .children(word);
    if !stays {
        return area.into_any_element();
    }
    area.id(hook::id("flowbar", "status"))
        .test_support()
        .role(Role::Status)
        .aria_label(said.to_owned())
        .into_any_element()
}

fn paint_fold(
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    bars: &[WaveBar],
    folded: f32,
    window: &mut Window,
) {
    let tone = crate::motion::blend(rgb(color::TEXT_PRIMARY), rgb(color::STATUS_SUCCESS), folded);
    let middle = (working::width() - BAR_WIDTH) / 2.0;
    for (bar, (x, _, width, height)) in bars.iter().zip(bar_rects(bars)) {
        let height = height + (FOLDED - height) * folded;
        let x = x + (middle - x) * folded;
        let rect = (x, (HEIGHT - height) / 2.0, width, height);
        if let Some(path) = rounded_bar(origin, rect) {
            let alpha = bar.alpha + (1.0 - bar.alpha) * folded;
            window.paint_path(path, Hsla::from(tone).opacity(alpha));
        }
    }
}

/// The first `drawn` part of the tick, as if a pen drew it.
fn tick_path(
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    drawn: f32,
) -> Option<gpui_kit::Path<gpui_kit::Pixels>> {
    if drawn <= 0.01 {
        return None;
    }
    let scale = TICK_SIZE / 24.0;
    let corners = TICK.map(|(x, y)| {
        (
            working::width() / 2.0 + (x - 12.0) * scale,
            HEIGHT / 2.0 + (y - 12.0) * scale,
        )
    });
    let legs = [(corners[0], corners[1]), (corners[1], corners[2])];
    let long = |(a, b): ((f32, f32), (f32, f32))| (b.0 - a.0).hypot(b.1 - a.1);
    let mut left = drawn.min(1.0) * (long(legs[0]) + long(legs[1]));
    // One shape, so the corner where the two lines meet is not painted twice.
    let mut path = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions::non_zero()));
    for leg in legs {
        if left <= 0.0 {
            break;
        }
        let part = (left / long(leg)).min(1.0);
        let (a, b) = leg;
        let end = (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
        round_line(&mut path, origin, a, end, TICK_LINE * scale / 2.0);
        left -= long(leg);
    }
    path.build().ok()
}

fn idle_bar(blur: f32) -> Div {
    let (bar, tone) = (div(), rgb(color::TEXT_SUBTLE));
    let bar = if blur > 0.0 {
        bar.shadow(soft_fill(tone, blur))
    } else {
        bar.bg(tone)
    };
    bar.w(px(BAR_WIDTH))
        .h(px(WAVE_REST))
        .flex_none()
        .rounded(px(BAR_WIDTH / 2.0))
}

/// The circles of a pill.
#[derive(Clone, Copy)]
enum Round {
    Cancel,
    Finish,
    /// Sends a result, a notice, or an offer away.
    Close,
    Undo,
    Recover,
    History,
    /// Adds the fixed word to the Dictionary.
    Add,
    /// Takes that Add back.
    UndoAdd,
    /// Stops a shortcut reading.
    Stop,
    /// Stops a shortcut reading before its first sound.
    EndWait,
    /// The one thing a note or a meeting offers.
    Answer(Ask),
    /// Turns its question down.
    Dismiss(Ask),
    /// Not a button: a call is being recorded.
    Recording,
}

impl Round {
    /// The id, what a screen reader says, and the mark.
    fn name(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Round::Cancel => ("cancel", "Cancel dictation", icon::CROSS),
            Round::Finish => ("finish", "Finish dictation", icon::CHECK),
            Round::Close => ("close", "Close", icon::CROSS),
            Round::Undo => ("undo", UNDO_LABEL, icon::UNDO),
            Round::Recover => ("recover", RECOVER_LABEL, icon::UNDO),
            Round::History => ("open-history", HISTORY_LABEL, icon::CLOCK),
            Round::Add => ("learn-add", LEARN_LABEL, icon::CHECK),
            Round::UndoAdd => ("learn-undo", "Undo add", icon::UNDO),
            Round::Stop => ("stop-reading", "Stop reading", icon::STOP),
            Round::EndWait => ("stop-reading", "Stop reading", icon::CROSS),
            Round::Answer(ask) => (
                "ask-answer",
                ask.button(),
                match ask {
                    Ask::KeepNote | Ask::Record(_) => icon::CHECK,
                    Ask::Recording { .. } | Ask::StillRecording => icon::STOP,
                    Ask::NoteSaved | Ask::NoteKept => icon::UNDO,
                },
            ),
            Round::Dismiss(ask) => (
                "ask-dismiss",
                ask.dismiss().unwrap_or_default(),
                icon::CROSS,
            ),
            Round::Recording => ("mark", "Recording", icon::DOT),
        }
    }

    /// The white circles: the one thing the pill is there for.
    fn is_main(self) -> bool {
        matches!(
            self,
            Round::Finish
                | Round::Add
                | Round::Recover
                | Round::Answer(Ask::KeepNote | Ask::Record(_))
        )
    }

    fn face(self) -> Face {
        let (_, _, icon) = self.name();
        let (fill, tone) = match self {
            Round::Recording => (color::ROUND_CANCEL, color::STATUS_ERROR),
            _ if self.is_main() => (color::ROUND_FINISH, color::ON_ROUND_FINISH),
            _ => (color::ROUND_CANCEL, color::TEXT_PRIMARY),
        };
        Face { fill, icon, tone }
    }

    fn hover(self) -> u32 {
        if self.is_main() {
            color::ROUND_FINISH_HOVER
        } else {
            color::ROUND_CANCEL_HOVER
        }
    }

    /// The words of the pill name this button while the pointer is on it. Stop shows while the
    /// pointer is on the pill, which tracks the hover itself.
    fn named_by_the_words(self) -> bool {
        !matches!(
            self,
            Round::Cancel
                | Round::Finish
                | Round::Close
                | Round::Stop
                | Round::EndWait
                | Round::Dismiss(_)
                | Round::Recording
        )
    }

    fn press(self, bar: &mut FlowBar, cx: &mut gpui_kit::Context<FlowBar>) {
        match self {
            Round::Cancel => bar.cancel(cx),
            Round::Finish => bar.finish(cx),
            Round::Close => bar.dismiss(cx),
            Round::Undo => bar.press_undo(cx),
            Round::Recover => bar.press_recover(cx),
            Round::History => bar.open_history(cx),
            Round::Add => bar.press_learn(false, cx),
            Round::UndoAdd => bar.press_learn(true, cx),
            Round::Stop | Round::EndWait => bar.stop_reading(cx),
            Round::Answer(ask) => bar.answer(ask, true, cx),
            Round::Dismiss(ask) => bar.answer(ask, false, cx),
            Round::Recording => {}
        }
    }
}

/// One circle of this frame. It is a button only as part of the look that is wanted: one on its
/// way out takes no press. It grows inside its 20 pt place, so nothing around it moves.
fn circle(
    circle: &Circle,
    round: Option<Round>,
    bar: Option<&Entity<FlowBar>>,
    blur: f32,
) -> Option<AnyElement> {
    if circle.alpha <= 0.0 && round.is_none() {
        return None;
    }
    let center = || div().flex().items_center().justify_center();
    let marks = circle.glyphs.iter().map(|glyph| {
        let side = size::ROUND_GLYPH * glyph.scale * circle.scale;
        let tone = rgb(glyph.tone);
        // A dot and a square are all ink, a cross or a tick is thin lines.
        let solid = glyph.icon == icon::DOT || glyph.icon == icon::STOP;
        let soft = || {
            let ink = if solid { 0.9 } else { 0.35 };
            smear(tone, px(side * 0.75), (side * 0.75, ink), blur)
        };
        let mark = || {
            div().flex_none().child(
                svg()
                    .path(glyph.icon)
                    .size(px(side))
                    .flex_none()
                    .text_color(tone),
            )
        };
        center()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .opacity(glyph.alpha)
            .child(hazed(blur, side, soft, mark))
    });
    let mut face = div()
        .relative()
        .size(px(ROUND_BUTTON * circle.scale))
        .flex_none()
        .rounded(px(radius::FULL))
        .children(marks);
    face = if blur > 0.0 {
        face.shadow(soft_fill(circle.fill, blur))
    } else {
        face.bg(circle.fill)
    };
    let place = center()
        .size(px(ROUND_BUTTON))
        .flex_none()
        .opacity(circle.alpha);
    let Some(round) = round else {
        return Some(place.child(face).into_any_element());
    };
    let (id, label, _) = round.name();
    if matches!(round, Round::Recording) {
        return Some(
            place
                .id(hook::id("flowbar", id))
                .test_support()
                .role(Role::Image)
                .aria_label(label)
                .cursor_default()
                // A press on the mark is not a press on the bar either: the mark does nothing.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(face)
                .into_any_element(),
        );
    }
    // A hover fill would draw a sharp circle in a blurred pill.
    if bar.is_some() && blur == 0.0 {
        face = face.hover(move |style| style.bg(rgb(round.hover())));
    }
    let mut button = place
        .id(hook::id("flowbar", id))
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        // A press on the button is not a press on the bar: no drag and no toggle.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(face);
    if let Some(bar) = bar {
        if round.named_by_the_words() {
            // The pop-up is only as big as the pill, so a tooltip would be cut off.
            let hovered = bar.clone();
            button = button.on_hover(move |inside: &bool, _: &mut Window, cx: &mut App| {
                hovered.update(cx, |bar, cx| bar.hover_button(*inside, cx));
            });
        }
        let bar = bar.clone();
        button = button.on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            bar.update(cx, |bar, cx| round.press(bar, cx));
        });
    }
    Some(button.into_any_element())
}

/// Draws fixed props with no controls. For the pixel tests. Props that were not measured are
/// measured with the window's fonts first.
#[cfg(any(test, feature = "pixel-tests"))]
pub struct Preview(pub Props);

#[cfg(any(test, feature = "pixel-tests"))]
impl gpui_kit::Render for Preview {
    fn render(&mut self, window: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        if self.0.text_width == 0.0 && !self.0.lines().is_empty() {
            measure(&mut self.0, window.text_system());
        }
        content(&self.0, None, true)
    }
}

#[cfg(test)]
mod tests;
