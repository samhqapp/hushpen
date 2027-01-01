//! How the flow bar moves. [`Motion::frame`] steps the bar's size, its coming and going, the
//! change from one look to the next, and the waveform from the bar's own clock, and dresses
//! the props of the state for that frame. A test drives every frame with plain numbers, and the
//! pixel tests draw any moment.
//!
//! A change of state is one calm move of [`MOVE_MS`]. The size eases from the old state to the
//! new one, the words that go fade out as the new ones fade in, and a circle that both looks
//! have stays where it is and only trades its mark and its color. One wave turns into the next
//! where it stands, and at the end of a dictation it folds into the green tick.

use super::view::{self, Circle, Face, Glyph, Layer, Layers, Look, Middle, Props, WaveBar};
use crate::theme::hud::color;
use gpui_kit::{Rgba, rgb};

/// How much of the motion plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Every change shows at once. For the tests of what the bar shows.
    Instant,
    /// Reduce Motion: nothing moves, scales or blurs. The bar fades in and out, its content
    /// crossfades, and the size changes while the pill is empty between the two.
    Crossfade,
    Full,
}

/// One change from a look to the next, start to end. Every part below is a share of it.
pub const MOVE_MS: f32 = 380.0;
/// The words that go, and the words that come: the new ones start before the old ones are gone.
const WORDS_OUT_MS: f32 = MOVE_MS * 0.38;
const WORDS_AFTER_MS: f32 = MOVE_MS * 0.3;
const WORDS_IN_MS: f32 = MOVE_MS * 0.62;
/// A circle that goes, and one that comes: it grows from [`CIRCLE_FROM`] of its size.
const CIRCLE_OUT_MS: f32 = MOVE_MS * 0.4;
const CIRCLE_AFTER_MS: f32 = MOVE_MS * 0.22;
const CIRCLE_IN_MS: f32 = MOVE_MS * 0.7;
const CIRCLE_FROM: f32 = 0.8;
/// The size of a mark as it comes into a circle that stays.
const MARK_FROM: f32 = 0.72;
/// The wave folds, and the tick draws itself.
const TICK_MS: f32 = MOVE_MS * 1.5;

/// The bar comes out of a blur and goes back into one, in its place and at its size.
const COME_MS: f32 = crate::motion::SLIDE.as_millis() as f32;
const GO_MS: f32 = crate::motion::AWAY.as_millis() as f32;
/// Reduce Motion: the old content fades out, then the new content fades in.
const FADE_OUT_MS: f32 = 100.0;
const FADE_IN_MS: f32 = 160.0;
/// A waveform bar rises fast and falls slower, so speech reads as a pulse and not as noise.
const WAVE_RISE_MS: f32 = 85.0;
const WAVE_FALL_MS: f32 = 240.0;
/// A step longer than this is a stall (a sleep, a busy main thread): the motion jumps on
/// instead of replaying it.
const MAX_STEP_S: f32 = 0.05;
/// One frame at 60 frames a second.
const FRAME_S: f32 = 1.0 / 60.0;

/// Fast at first, then slow into place: the bar coming and going.
pub fn ease_out(done: f32) -> f32 {
    1.0 - (1.0 - done.clamp(0.0, 1.0)).powi(3)
}

/// Slow at both ends. The fades use it, so a short fade has no hard first frame.
pub fn smooth(done: f32) -> f32 {
    let t = done.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far [`smooth`] is when it shows `value`.
fn smooth_at(value: f32) -> f32 {
    0.5 - ((1.0 - 2.0 * value.clamp(0.0, 1.0)).asin() / 3.0).sin()
}

/// The cubic Bézier curve (.3, 0, .12, 1): it starts softly and takes a long, calm end.
pub fn calm(done: f32) -> f32 {
    let done = done.clamp(0.0, 1.0);
    if done == 0.0 || done == 1.0 {
        return done;
    }
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..18 {
        let t = (low + high) / 2.0;
        let x = 3.0 * t * (1.0 - t) * (1.0 - t) * 0.3 + 3.0 * t * t * (1.0 - t) * 0.12 + t * t * t;
        if x < done {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) / 2.0;
    3.0 * t * t * (1.0 - t) + t * t * t
}

/// One value on its way to a goal. A new goal starts from where the value is.
#[derive(Debug, Clone, Copy)]
struct Ease {
    value: f32,
    from: f32,
    to: f32,
    start: u64,
    over: f32,
    curve: fn(f32) -> f32,
}

impl Ease {
    fn at(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            start: 0,
            over: 0.0,
            curve: smooth,
        }
    }

    fn go(&mut self, to: f32, now: u64, delay: f32, over: f32, curve: fn(f32) -> f32) {
        if to == self.to {
            return;
        }
        *self = Self {
            value: self.value,
            from: self.value,
            to,
            start: now + delay as u64,
            over,
            curve,
        };
    }

    fn step(&mut self, now: u64) {
        let done = now.saturating_sub(self.start) as f32 / self.over.max(1.0);
        self.value = if done >= 1.0 || self.from == self.to {
            self.to
        } else {
            self.from + (self.to - self.from) * (self.curve)(done)
        };
    }

    fn done(&self) -> bool {
        self.value == self.to
    }
}

/// The place of one circle: one fill, and the marks that trade places in it.
#[derive(Debug)]
struct Slot {
    face: Option<Face>,
    alpha: Ease,
    fill: (Rgba, Rgba),
    blend: Ease,
    marks: Vec<(Face, Ease)>,
}

impl Slot {
    fn settled(face: Option<Face>) -> Self {
        let fill = rgb(face.map_or(color::ROUND_CANCEL, |face| face.fill));
        Self {
            face,
            alpha: Ease::at(if face.is_some() { 1.0 } else { 0.0 }),
            fill: (fill, fill),
            blend: Ease::at(1.0),
            marks: face.map(|face| (face, Ease::at(1.0))).into_iter().collect(),
        }
    }

    fn fill(&self) -> Rgba {
        crate::motion::blend(self.fill.0, self.fill.1, self.blend.value)
    }

    fn want(&mut self, face: Option<Face>, now: u64) {
        if self.face == face {
            return;
        }
        self.face = face;
        let Some(face) = face else {
            self.alpha.go(0.0, now, 0.0, CIRCLE_OUT_MS, smooth);
            return;
        };
        // A circle that shows in both looks never leaves: only its mark and its color change.
        let stays = self.alpha.value > 0.05;
        let after = if stays { 0.0 } else { CIRCLE_AFTER_MS };
        self.alpha.go(1.0, now, after, CIRCLE_IN_MS, smooth);
        if stays {
            self.fill = (self.fill(), rgb(face.fill));
            self.blend = Ease::at(0.0);
            self.blend.go(1.0, now, 0.0, MOVE_MS, smooth);
        } else {
            self.fill = (rgb(face.fill), rgb(face.fill));
            self.blend = Ease::at(1.0);
            self.marks.clear();
        }
        let same = |mark: &Face| mark.icon == face.icon && mark.tone == face.tone;
        for (mark, alpha) in &mut self.marks {
            if same(mark) {
                alpha.go(1.0, now, 0.0, CIRCLE_IN_MS, smooth);
            } else {
                alpha.go(0.0, now, 0.0, CIRCLE_OUT_MS, smooth);
            }
        }
        if !self.marks.iter().any(|(mark, _)| same(mark)) {
            let mut alpha = Ease::at(if stays { 0.0 } else { 1.0 });
            alpha.go(1.0, now, CIRCLE_OUT_MS * 0.6, CIRCLE_IN_MS, smooth);
            self.marks.push((face, alpha));
        }
    }

    fn step(&mut self, now: u64) {
        self.alpha.step(now);
        self.blend.step(now);
        for (_, alpha) in &mut self.marks {
            alpha.step(now);
        }
        self.marks
            .retain(|(_, alpha)| alpha.to > 0.0 || alpha.value > 0.0);
    }

    fn done(&self) -> bool {
        self.alpha.done() && self.blend.done() && self.marks.iter().all(|(_, alpha)| alpha.done())
    }

    fn circle(&self) -> Circle {
        Circle {
            alpha: self.alpha.value,
            scale: CIRCLE_FROM + (1.0 - CIRCLE_FROM) * self.alpha.value,
            fill: self.fill(),
            glyphs: self
                .marks
                .iter()
                .map(|(face, alpha)| Glyph {
                    icon: face.icon,
                    tone: face.tone,
                    alpha: alpha.value,
                    scale: MARK_FROM + (1.0 - MARK_FROM) * alpha.value,
                })
                .collect(),
        }
    }
}

/// One middle, coming, staying, or on its way out.
#[derive(Debug)]
struct Part {
    middle: Middle,
    alpha: Ease,
    room: f32,
    /// The wave it had as it began to go, or the wave the tick folds from.
    bars: Option<Vec<WaveBar>>,
    since: u64,
}

impl Part {
    fn ticking(&self, now: u64) -> bool {
        matches!(self.middle, Middle::Tick(_)) && self.tick(now) < 1.0
    }

    fn tick(&self, now: u64) -> f32 {
        (now.saturating_sub(self.since) as f32 / TICK_MS).min(1.0)
    }
}

/// Reduce Motion: the look that goes, and its opacity as the change began.
#[derive(Debug)]
struct Fade {
    since: u64,
    prev: Layers,
    from: f32,
    /// The size the bar keeps while the old content fades out.
    hold: (f32, f32),
}

#[derive(Debug)]
pub struct Motion {
    width: Ease,
    height: Ease,
    /// How far the bar is there, 0 to 1, at an even pace. The drawn opacity eases it.
    there: f32,
    leaving: bool,
    wave: Vec<f32>,
    last_ms: Option<u64>,
    left: Slot,
    right: Slot,
    parts: Vec<Part>,
    /// The wave the drawn wave turns from, and how far it is.
    morph: Option<(Vec<WaveBar>, Ease)>,
    fade: Option<Fade>,
    /// The props drawn on the last frame: the look a new change starts from.
    drawn: Option<Props>,
    now: u64,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            width: Ease::at(0.0),
            height: Ease::at(0.0),
            there: 0.0,
            leaving: false,
            wave: Vec::new(),
            last_ms: None,
            left: Slot::settled(None),
            right: Slot::settled(None),
            parts: Vec::new(),
            morph: None,
            fade: None,
            drawn: None,
            now: 0,
        }
    }
}

impl Motion {
    /// Steps every value to `now_ms` and returns `props`, the look the bar wants, dressed for
    /// this frame. `shown` false sends the bar away with the look it has. `wave` is where each
    /// waveform bar wants to be, 0 to 1, and is empty when no waveform shows.
    pub fn frame(
        &mut self,
        now_ms: u64,
        mut props: Props,
        shown: bool,
        wave: &[f32],
        mode: Mode,
    ) -> Props {
        // A bar at rest ticks slowly, so the first step of a new move would be a long one: it
        // moves one frame instead.
        let resting = self.is_settled();
        let dt = match self.last_ms.replace(now_ms) {
            Some(last) => {
                let dt = (now_ms.saturating_sub(last) as f32 / 1000.0).min(MAX_STEP_S);
                if resting { dt.min(FRAME_S) } else { dt }
            }
            None => 0.0,
        };
        self.now = now_ms;
        let goal = view::size_of(&props);
        let look = view::look(&props);
        let appears = shown && self.is_gone();
        self.wave.resize(wave.len(), 0.0);
        if appears {
            // A bar that appears starts at the size of its state and fades in.
            self.settle(&look, &props, goal);
            self.wave.copy_from_slice(wave);
            if mode == Mode::Full
                && let Some(part) = self.parts.last_mut()
            {
                part.since = now_ms;
            }
        }
        match mode {
            Mode::Full => {
                self.fade = None;
                if !appears {
                    self.turn(&look, &props, goal, now_ms);
                }
                self.step(now_ms);
                self.step_presence(shown, dt);
                for (drawn, wanted) in self.wave.iter_mut().zip(wave) {
                    let ms = if wanted > drawn {
                        WAVE_RISE_MS
                    } else {
                        WAVE_FALL_MS
                    };
                    *drawn += (wanted - *drawn) * (1.0 - (-dt * 1000.0 / ms).exp());
                }
            }
            Mode::Instant | Mode::Crossfade => {
                if mode == Mode::Instant || appears {
                    self.fade = None;
                } else {
                    self.begin_fade(&look, &props, now_ms);
                }
                self.settle(&look, &props, goal);
                if let Some(fade) = &self.fade
                    && fade.elapsed(now_ms) < FADE_OUT_MS
                {
                    self.width = Ease::at(fade.hold.0);
                    self.height = Ease::at(fade.hold.1);
                }
                if mode == Mode::Instant {
                    self.there = if shown { 1.0 } else { 0.0 };
                    self.leaving = !shown;
                } else {
                    self.step_presence(shown, dt);
                }
                self.wave.copy_from_slice(wave);
            }
        }

        props.levels = self.wave.clone();
        props.frame = Some(self.size());
        let presence = self.presence();
        props.presence = presence;
        // The blur clears at an even pace while the opacity does most of its way early, so the
        // bar is there at once and then comes into focus.
        props.blur = if mode == Mode::Full {
            crate::motion::HAZE * (1.0 - presence).sqrt()
        } else {
            0.0
        };
        props.morph = self
            .morph
            .as_ref()
            .map(|(from, done)| (from.clone(), done.value));
        props.layers = self.layers(&props, now_ms);
        if shown {
            self.drawn = Some(props.clone());
        }
        props
    }

    /// Every part at once in its place, with nothing left of the look before.
    fn settle(&mut self, look: &Look, props: &Props, goal: (f32, f32)) {
        self.width = Ease::at(goal.0);
        self.height = Ease::at(goal.1);
        self.left = Slot::settled(look.left_face());
        self.right = Slot::settled(look.right_face());
        self.parts = vec![Part {
            middle: look.middle.clone(),
            alpha: Ease::at(1.0),
            room: view::line_room(props),
            bars: None,
            since: 0,
        }];
        self.morph = None;
    }

    /// Sends every part toward `look`. A part that is already on its way there goes on.
    fn turn(&mut self, look: &Look, props: &Props, goal: (f32, f32), now: u64) {
        self.width.go(goal.0, now, 0.0, MOVE_MS, calm);
        self.height.go(goal.1, now, 0.0, MOVE_MS, calm);
        self.left.want(look.left_face(), now);
        self.right.want(look.right_face(), now);

        let room = view::line_room(props);
        let was = self.drawn.as_ref();
        let old_wave = || was.and_then(view::drawn_wave);
        if let Some(part) = self.parts.last_mut()
            && part.middle.stays(&look.middle)
        {
            if look.middle == Middle::Wave
                && was.is_some_and(|was| was.state != props.state)
                && let Some(from) = old_wave()
            {
                let mut done = Ease::at(0.0);
                done.go(1.0, now, 0.0, MOVE_MS, smooth);
                self.morph = Some((from, done));
            }
            part.middle = look.middle.clone();
            part.room = room;
            return;
        }

        let wave = old_wave();
        let was_wave = self
            .parts
            .last()
            .is_some_and(|part| part.middle == Middle::Wave);
        if let Some(part) = self.parts.last_mut() {
            part.alpha.go(0.0, now, 0.0, WORDS_OUT_MS, smooth);
            if matches!(part.middle, Middle::Wave | Middle::Busy(_)) {
                part.bars = wave.clone();
            }
        }
        self.morph = None;
        // The everyday end: the bars become the tick, so nothing fades.
        let folds = was_wave && matches!(look.middle, Middle::Tick(_)) && wave.is_some();
        if folds {
            self.parts.pop();
        }
        // A look that comes back while it still goes turns around.
        let back = self
            .parts
            .iter()
            .position(|part| part.middle.stays(&look.middle))
            .map(|at| self.parts.remove(at));
        let mut part = back.unwrap_or_else(|| Part {
            middle: look.middle.clone(),
            alpha: Ease::at(if folds { 1.0 } else { 0.0 }),
            room,
            bars: None,
            since: if folds {
                now
            } else {
                now + WORDS_AFTER_MS as u64
            },
        });
        let after = if part.alpha.value > 0.0 {
            0.0
        } else {
            WORDS_AFTER_MS
        };
        part.alpha.go(1.0, now, after, WORDS_IN_MS, smooth);
        part.middle = look.middle.clone();
        part.room = room;
        part.bars = wave.filter(|_| folds);
        self.parts.push(part);
    }

    fn step(&mut self, now: u64) {
        self.width.step(now);
        self.height.step(now);
        self.left.step(now);
        self.right.step(now);
        for part in &mut self.parts {
            part.alpha.step(now);
        }
        self.parts
            .retain(|part| part.alpha.to > 0.0 || part.alpha.value > 0.0);
        if let Some((_, done)) = &mut self.morph {
            done.step(now);
            if done.done() {
                self.morph = None;
            }
        }
    }

    /// Reduce Motion: a new look keeps the old one to fade out first.
    fn begin_fade(&mut self, look: &Look, props: &Props, now: u64) {
        if self
            .fade
            .as_ref()
            .is_some_and(|fade| fade.elapsed(now) >= FADE_OUT_MS + FADE_IN_MS)
        {
            self.fade = None;
        }
        let Some(drawn) = &self.drawn else { return };
        let old = view::look(drawn);
        let same = old.left_face() == look.left_face()
            && old.right_face() == look.right_face()
            && old.middle.stays(&look.middle)
            && drawn.state == props.state;
        // A look that comes while the old one still fades out takes the place of one that
        // never showed.
        if same
            || self
                .fade
                .as_ref()
                .is_some_and(|fade| fade.elapsed(now) < FADE_OUT_MS)
        {
            return;
        }
        let from = self.fade.as_ref().map_or(1.0, |fade| fade.coming(now));
        let mut prev = view::at_rest(drawn);
        if let Some(part) = prev.middles.last_mut() {
            part.bars = view::drawn_wave(drawn);
        }
        self.fade = Some(Fade {
            since: now,
            prev,
            from,
            hold: self.size(),
        });
    }

    fn step_presence(&mut self, shown: bool, dt: f32) {
        let leaving = !shown;
        if leaving != self.leaving {
            // The opacity goes on from where it is, on the curve of the new direction.
            let opacity = self.presence();
            self.there = if leaving {
                smooth_at(opacity)
            } else {
                1.0 - (1.0 - opacity).cbrt()
            };
            self.leaving = leaving;
        }
        self.there = if shown {
            (self.there + dt * 1000.0 / COME_MS).min(1.0)
        } else {
            (self.there - dt * 1000.0 / GO_MS).max(0.0)
        };
    }

    /// The parts of this frame, or `None` with every part in its place.
    fn layers(&self, props: &Props, now: u64) -> Option<Layers> {
        if let Some(fade) = &self.fade {
            let elapsed = fade.elapsed(now);
            return if elapsed < FADE_OUT_MS {
                let alpha = fade.from * (1.0 - smooth(elapsed / FADE_OUT_MS));
                Some(faded(fade.prev.clone(), alpha))
            } else if elapsed < FADE_OUT_MS + FADE_IN_MS {
                Some(faded(view::at_rest(props), fade.coming(now)))
            } else {
                None
            };
        }
        if self.parts_done() {
            return None;
        }
        Some(Layers {
            left: self.left.circle(),
            right: self.right.circle(),
            middles: self
                .parts
                .iter()
                .map(|part| Layer {
                    middle: part.middle.clone(),
                    alpha: part.alpha.value,
                    room: part.room,
                    bars: part.bars.clone(),
                    done: part.tick(now),
                })
                .collect(),
        })
    }

    fn parts_done(&self) -> bool {
        self.left.done()
            && self.right.done()
            && self.parts.len() <= 1
            && self
                .parts
                .iter()
                .all(|part| part.alpha.done() && !part.ticking(self.now))
    }

    /// The window size on this frame. Never smaller than one pixel.
    pub fn size(&self) -> (f32, f32) {
        (self.width.value.max(1.0), self.height.value.max(1.0))
    }

    /// The opacity of the whole bar: 0 when gone, 1 when fully shown.
    pub fn presence(&self) -> f32 {
        if self.leaving {
            smooth(self.there)
        } else {
            ease_out(self.there)
        }
    }

    /// The bar has faded out to nothing, so its window can go.
    pub fn is_gone(&self) -> bool {
        self.there <= 0.0
    }

    /// Nothing moves until the goal changes, so the bar can tick slowly again.
    pub fn is_settled(&self) -> bool {
        self.width.done()
            && self.height.done()
            && if self.leaving {
                self.is_gone()
            } else {
                self.there >= 1.0
            }
            && self.parts_done()
            && self.morph.is_none()
            && self.fade.is_none()
    }
}

impl Fade {
    fn elapsed(&self, now: u64) -> f32 {
        now.saturating_sub(self.since) as f32
    }

    /// The opacity of the look that comes.
    fn coming(&self, now: u64) -> f32 {
        smooth((self.elapsed(now) - FADE_OUT_MS) / FADE_IN_MS)
    }
}

fn faded(mut layers: Layers, alpha: f32) -> Layers {
    layers.left.alpha *= alpha;
    layers.right.alpha *= alpha;
    for part in &mut layers.middles {
        part.alpha *= alpha;
    }
    layers
}

#[cfg(test)]
mod tests;
