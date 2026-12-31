//! The model helper: three answers over the speech models put them in order, the best one first.
//! The questions are what matters more, whether RAM does, and how long you talk on average. The
//! language comes from `dictation.language`. The website asks the same questions with the same
//! rules, and the numbers behind the order are in [`hushpen_core::catalog::measured`].

use super::{ModelKind, Models, Row};
use crate::hook;
use crate::motion;
use crate::theme::{HEADING, Palette, SECONDARY, StyledType, TITLE, size, space};
use crate::ui;
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, relative,
};
use hushpen_core::catalog::measured::{self, Measured};
use hushpen_core::language;
use serde_json::{Value, json};

const GOAL: &str = "ui.modelsGoal";
const SAVE_RAM: &str = "ui.modelsSaveRam";
const TALK: &str = "ui.modelsTalk";

/// A model that needs this much memory or more fades when RAM matters.
const HEAVY: u64 = 700_000_000;
/// A model this many points under the best one goes below the others, however fast it is.
const FAR_BELOW: f32 = 8.0;

/// The times the bar shows, in seconds. The first and the last one are open ends: about 10
/// seconds, and 30 minutes or more.
pub(super) const STEPS: [u32; 13] = [10, 15, 20, 30, 45, 60, 120, 180, 300, 600, 900, 1200, 1800];
/// The times under the bar.
const TICKS: [u32; 6] = [10, 30, 60, 300, 600, 1800];
const LONGEST: u32 = 1800;

pub(super) const TALK_QUESTION: &str = "On average, how long do you talk?";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goal {
    Speed,
    Balanced,
    Accuracy,
}

impl Goal {
    const ALL: [Goal; 3] = [Goal::Speed, Goal::Balanced, Goal::Accuracy];

    fn key(self) -> &'static str {
        match self {
            Goal::Speed => "speed",
            Goal::Balanced => "balanced",
            Goal::Accuracy => "accuracy",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Goal::Speed => "Speed",
            Goal::Balanced => "Balanced",
            Goal::Accuracy => "Accuracy",
        }
    }

    /// How much speed counts, before the length of the talk adds to it.
    fn speed(self) -> f32 {
        match self {
            Goal::Speed => 0.8,
            Goal::Balanced => 0.45,
            Goal::Accuracy => 0.1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Answers {
    pub goal: Goal,
    /// Models that need a lot of memory go down and fade.
    pub save_ram: bool,
    /// Where the time bar stands, from 0 to 1.
    pub talk: f32,
}

/// Where `seconds` stands on the bar. Equal steps multiply the time, so short talk has room too.
pub(super) fn place_of(seconds: u32) -> f32 {
    let first = STEPS[0] as f32;
    (seconds as f32 / first).ln() / (LONGEST as f32 / first).ln()
}

/// The round time at `place` on the bar: the closest one of [`STEPS`].
pub(super) fn talk_at(place: f32) -> u32 {
    STEPS
        .into_iter()
        .min_by(|a, b| {
            let away = |seconds: u32| (place_of(seconds) - place).abs();
            away(*a).total_cmp(&away(*b))
        })
        .unwrap_or(LONGEST)
}

fn short(seconds: u32) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m", seconds / 60)
    }
}

/// The time beside the question, such as `~45s`, `~2m` and `30m+`.
pub(super) fn reading(seconds: u32) -> String {
    if seconds == LONGEST {
        format!("{}+", short(seconds))
    } else {
        format!("~{}", short(seconds))
    }
}

/// The time as a screen reader says it.
pub(super) fn aloud(seconds: u32) -> String {
    match seconds {
        LONGEST => "30 minutes or more".to_owned(),
        60 => "about 1 minute".to_owned(),
        1..60 => format!("about {seconds} seconds"),
        _ => format!("about {} minutes", seconds / 60),
    }
}

/// A timed length, as the name of its column.
pub(super) fn length_text(seconds: u32) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{} min", seconds / 60)
    }
}

/// What the order needs to know about one model.
#[derive(Debug, Clone, Copy)]
struct Contender {
    /// The test results, and the words right in the language of the user.
    tested: Option<(&'static Measured, f32)>,
    /// Peak memory in bytes.
    ram: u64,
    knows_language: bool,
}

/// The models in order, as their indices in `models`, and the best one. Speed counts more for
/// long talk, because there you wait longer. Below the ranked models come, in this order, the ones
/// far less accurate, the ones that need too much memory, the ones with no test in the language,
/// and the ones that do not know it.
fn rank(models: &[Contender], answers: Answers) -> (Vec<usize>, Option<usize>) {
    let heavy = |model: &Contender| answers.save_ram && model.ram >= HEAVY;
    let tested = |index: &usize| models[*index].knows_language && models[*index].tested.is_some();
    let mut pool: Vec<usize> = (0..models.len())
        .filter(|index| tested(index) && !heavy(&models[*index]))
        .collect();
    if pool.is_empty() {
        // Every tested model is a large one, so the smallest of them has to do.
        pool.extend(
            (0..models.len())
                .filter(tested)
                .min_by_key(|index| models[*index].ram),
        );
    }
    let talk = talk_at(answers.talk) as f32;
    let numbers = |index: usize| {
        models[index]
            .tested
            .map_or((0.0, f32::MAX), |(model, right)| {
                (right, model.estimate(talk))
            })
    };
    let top = pool
        .iter()
        .map(|&index| numbers(index).0)
        .fold(f32::MIN, f32::max);
    let main: Vec<usize> = pool
        .iter()
        .copied()
        .filter(|&index| numbers(index).0 > top - FAR_BELOW)
        .collect();
    let over = |pick: fn((f32, f32)) -> f32, start: f32, best: fn(f32, f32) -> f32| {
        main.iter()
            .map(|&index| pick(numbers(index)))
            .fold(start, best)
    };
    let lowest = over(|(right, _)| right, f32::MAX, f32::min);
    let fastest = over(|(_, time)| time, f32::MAX, f32::min);
    let slowest = over(|(_, time)| time, f32::MIN, f32::max);
    let weight = answers.goal.speed() + answers.talk / 4.0;
    let value = |index: usize| {
        let (right, time) = numbers(index);
        let speed = if slowest > fastest {
            1.0 - (time / fastest).ln() / (slowest / fastest).ln()
        } else {
            1.0
        };
        let accuracy = if top > lowest {
            (right - lowest) / (top - lowest)
        } else {
            1.0
        };
        weight * speed + (1.0 - weight) * accuracy
    };
    let group = |index: usize| {
        let model = &models[index];
        if main.contains(&index) {
            0
        } else if pool.contains(&index) {
            1
        } else if tested(&index) {
            2
        } else if model.knows_language {
            3
        } else {
            4
        }
    };
    let mut order: Vec<usize> = (0..models.len()).collect();
    // The sort is stable, so models with no test keep the order of the catalog.
    order.sort_by(|&a, &b| {
        group(a).cmp(&group(b)).then_with(|| {
            if group(a) > 2 {
                std::cmp::Ordering::Equal
            } else {
                value(b).total_cmp(&value(a))
            }
        })
    });
    let best = order.first().copied().filter(|&index| group(index) == 0);
    (order, best)
}

/// What the "Words right" column says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Words {
    Right(f32),
    /// Our test of the model runs.
    InTest,
    /// No test in the language of the user.
    NotTested,
    /// The model does not know the language of the user.
    Unknown,
}

/// Where the answers put one row of the table, and what its columns show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Standing {
    pub place: usize,
    pub best: bool,
    /// The model needs a lot of memory, and RAM matters. It stays usable.
    pub faded: bool,
    pub words: Words,
    /// The measured seconds for [`Models::shown_length`].
    pub time: Option<f32>,
}

/// The standing of each of `rows`, in their order. A row of packs lists all of them.
pub(super) fn standings(models: &Models, rows: &[Vec<&Row>]) -> Vec<Standing> {
    let answers = models.answers();
    let code = models.talk_language();
    let contenders: Vec<Contender> = rows
        .iter()
        .map(|packs| Contender {
            tested: packs.iter().find_map(|row| {
                let model = measured::measured(&row.entry.id)?;
                Some((model, model.right(code)?))
            }),
            ram: packs
                .iter()
                .filter_map(|row| row.entry.info.as_ref())
                .map(|info| info.ram_peak_bytes)
                .max()
                .unwrap_or(0),
            knows_language: packs.iter().any(|row| row.entry.supports_language(code)),
        })
        .collect();
    let (order, best) = rank(&contenders, answers);
    let length = models.shown_length();
    contenders
        .iter()
        .enumerate()
        .map(|(index, model)| Standing {
            place: order
                .iter()
                .position(|other| *other == index)
                .unwrap_or(index),
            best: best == Some(index),
            faded: answers.save_ram && model.ram >= HEAVY && best != Some(index),
            words: match model.tested {
                _ if !model.knows_language => Words::Unknown,
                Some((_, right)) => Words::Right(right),
                None if rows[index].iter().any(|row| row.entry.is_tinyasr()) => Words::InTest,
                None => Words::NotTested,
            },
            time: rows[index]
                .iter()
                .find_map(|row| measured::measured(&row.entry.id))
                .filter(|_| model.knows_language)
                .and_then(|model| model.time(length)),
        })
        .collect()
}

impl Models {
    pub(super) fn answers(&self) -> Answers {
        let get = |key: &str| self.storage.settings.get(key);
        Answers {
            goal: get(GOAL)
                .and_then(|value| {
                    Goal::ALL
                        .into_iter()
                        .find(|goal| value.as_str() == Some(goal.key()))
                })
                .unwrap_or(Goal::Balanced),
            save_ram: get(SAVE_RAM).and_then(|value| value.as_bool()) == Some(true),
            talk: get(TALK)
                .and_then(|value| value.as_f64())
                .map_or(0.28, |talk| talk as f32),
        }
    }

    /// The language that picks the test results: the one you dictate in. With automatic detection
    /// it is English, the one test every model has.
    pub(super) fn talk_language(&self) -> &'static str {
        let setting = self.language();
        language::LANGUAGES
            .iter()
            .map(|(code, _)| *code)
            .find(|code| *code == setting)
            .unwrap_or("en")
    }

    /// The length of the time column: the measured one closest to the answer.
    pub(super) fn shown_length(&self) -> u32 {
        measured::shown_length(talk_at(self.answers().talk) as f32)
    }

    fn save_answer(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        if let Err(error) = self.storage.settings.set_internal_later(key, value) {
            log::warn!("MODELS_HELPER could not save {key}: {error}");
        }
        self.answered = Some(cx.background_executor().now());
        cx.notify();
    }

    /// Whether rows may still be on the way to the places of the last answer.
    pub(super) fn reorders(&self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        motion::animates(cx)
            && self
                .answered
                .is_some_and(|at| now.saturating_duration_since(at) < motion::CALM)
    }

    fn set_goal(&mut self, key: &'static str, cx: &mut Context<Self>) {
        hook::record_event("models", &format!("goal {key}"));
        self.save_answer(GOAL, json!(key), cx);
    }

    fn set_save_ram(&mut self, save: bool, cx: &mut Context<Self>) {
        hook::record_event("models", &format!("save ram {save}"));
        self.save_answer(SAVE_RAM, json!(save), cx);
    }

    /// Puts the time bar at `place`, from 0 to 1.
    pub(super) fn set_talk(&mut self, place: f32, cx: &mut Context<Self>) {
        self.save_answer(TALK, json!(place.clamp(0.0, 1.0)), cx);
    }

    pub(super) fn answers_json(&self) -> Value {
        let answers = self.answers();
        json!({
            "goal": answers.goal.key(),
            "save_ram": answers.save_ram,
            "talk": talk_at(answers.talk),
            "language": self.talk_language(),
        })
    }
}

/// The three questions, between the title of the speech card and its rows.
pub(super) fn questions(palette: Palette, models: &Entity<Models>, cx: &App) -> AnyElement {
    let me = models.read(cx);
    let answers = me.answers();
    let [goal_focus, ram_focus] = &me.helper_focus;
    let question = |text: &'static str| {
        div()
            .text_token(HEADING)
            .text_color(palette.label)
            .child(text)
    };
    let part = |text: &'static str, control: AnyElement| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(space::SM))
            .child(question(text))
            .child(control)
    };
    let goal = ui::wide_segmented(
        palette,
        hook::id("models", "helper.goal"),
        "What matters more?",
        &Goal::ALL.map(|goal| (goal.key(), goal.title())),
        answers.goal.key(),
        goal_focus,
        {
            let models = models.clone();
            move |key, _, cx| models.update(cx, |models, cx| models.set_goal(key, cx))
        },
    );
    let ram = ui::wide_segmented(
        palette,
        hook::id("models", "helper.ram"),
        "Do you worry about RAM?",
        &[("no", "No"), ("yes", "Yes")],
        if answers.save_ram { "yes" } else { "no" },
        ram_focus,
        {
            let models = models.clone();
            move |key, _, cx| models.update(cx, |models, cx| models.set_save_ram(key == "yes", cx))
        },
    );
    let talk = talk_at(answers.talk);
    div()
        .flex()
        .flex_col()
        .gap(px(size::CARD_GAP))
        .w_full()
        .flex_none()
        .px(px(size::ROW_PADDING))
        .pt(px(space::XS))
        .pb(px(space::MD))
        .child(
            div()
                .flex()
                .gap(px(size::ROW_PADDING))
                .child(part("What matters more?", goal.into_any_element()))
                .child(part("Do you worry about RAM?", ram.into_any_element())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pb(px(space::SM))
                        .child(question(TALK_QUESTION))
                        .child(
                            div()
                                .id(hook::id("models", "helper.time"))
                                .test_support()
                                .aria_label(aloud(talk))
                                .text_token(TITLE)
                                .text_color(palette.label)
                                .whitespace_nowrap()
                                .child(reading(talk)),
                        ),
                )
                .child(me.talk_bar.clone())
                .child(ticks(palette)),
        )
        .into_any_element()
}

/// The times under the bar. The first and the last one stay inside its ends.
fn ticks(palette: Palette) -> impl IntoElement {
    const WIDTH: f32 = 60.0;
    div()
        .relative()
        .h(px(20.0))
        .mt(px(space::XS))
        .text_token(SECONDARY)
        .text_color(palette.label_secondary)
        .children(TICKS.map(|seconds| {
            let open = seconds == STEPS[0] || seconds == LONGEST;
            let tick = div()
                .absolute()
                .top_0()
                .w(px(WIDTH))
                .whitespace_nowrap()
                .child(if open {
                    reading(seconds)
                } else {
                    short(seconds)
                });
            if seconds == STEPS[0] {
                tick.left_0()
            } else if seconds == LONGEST {
                tick.right_0().text_right()
            } else {
                tick.left(relative(place_of(seconds)))
                    .ml(px(-WIDTH / 2.0))
                    .text_center()
            }
        }))
}

/// Whether the helper shows over the rows of `kind`: it orders the speech models, and it steps
/// aside while a search is on.
pub(super) fn shows(models: &Models, kind: ModelKind) -> bool {
    kind == ModelKind::Speech
        && models.query().trim().is_empty()
        && models.of_kind(kind).1.len() > 1
}

/// The next place of the bar for an arrow key: the round time before or after the shown one.
pub(super) fn stepped(place: f32, up: bool) -> f32 {
    let shown = talk_at(place);
    let at = STEPS.iter().position(|step| *step == shown).unwrap_or(0);
    let next = if up {
        (at + 1).min(STEPS.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    place_of(STEPS[next])
}

#[cfg(test)]
#[path = "helper_tests.rs"]
mod tests;
