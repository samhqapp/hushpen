//! The path at the top of General: the five things a dictation goes through, from the key to the
//! app, each with its value now. A step that is off is dashed, one that cannot work is red, and a
//! click opens the place that changes or fixes it.

use super::{Page, settings_id};
use crate::motion;
use crate::settings::pages::{Place, SettingsPage};
use crate::settings::{AiStatus, Settings, slots};
use crate::theme::trial::{self, Blocked};
use crate::theme::{
    self, BODY, BUTTON, HEADING, Palette, SECONDARY, StyledType, radius, size, space,
};
use crate::ui;
use crate::views::View;
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Role, StatefulInteractiveElement, Styled, Window, div, px, relative,
    svg,
};
use hushpen_core::permission::{CheckId, Status};
use hushpen_core::shortcut::Slot;

/// One stop of a dictation on its way from the key to the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Key,
    Microphone,
    Model,
    Cleanup,
    App,
}

/// How a step stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    On,
    /// The person turned it off, so the path goes around it.
    Off,
    /// It cannot work until something is fixed there.
    Broken(Place),
}

impl Step {
    const ALL: [Step; 5] = [
        Step::Key,
        Step::Microphone,
        Step::Model,
        Step::Cleanup,
        Step::App,
    ];

    fn name(self) -> &'static str {
        match self {
            Step::Key => "Key",
            Step::Microphone => "Microphone",
            Step::Model => "Speech model",
            Step::Cleanup => "AI cleanup",
            Step::App => "Your app",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Step::Key => "key",
            Step::Microphone => "microphone",
            Step::Model => "model",
            Step::Cleanup => "cleanup",
            Step::App => "app",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Step::Key => IconName::Keyboard,
            Step::Microphone => IconName::Mic,
            Step::Model => IconName::Cpu,
            Step::Cleanup => IconName::Type,
            Step::App => IconName::Monitor,
        }
    }

    /// The place that sets the step.
    fn home(self) -> Place {
        match self {
            Step::Key => Place::Page(SettingsPage::Shortcuts),
            Step::Microphone => Place::Page(SettingsPage::Sound),
            Step::Model => Place::View(View::Models),
            Step::Cleanup => Place::Page(SettingsPage::Cleanup),
            Step::App => Place::Page(SettingsPage::Dictation),
        }
    }

    /// What a click on the step opens.
    fn opens(self, state: State) -> Place {
        match state {
            State::Broken(fix) => fix,
            State::On | State::Off => self.home(),
        }
    }

    /// What a click on the step does about a fault there, in one word.
    fn remedy(self, state: State) -> &'static str {
        match (self, state) {
            (_, State::Broken(PERMISSIONS)) => "Allow",
            (Step::Key, _) => "Change",
            (Step::Cleanup, _) => "Download",
            _ => "Choose",
        }
    }
}

const PERMISSIONS: Place = Place::Page(SettingsPage::Permissions);

/// What the settings and the system say about the path now.
#[derive(Debug, Clone, Default)]
struct Facts {
    /// The system keeps the keys from Hushpen.
    keys_blocked: bool,
    /// Another app has the shortcut.
    key_taken: bool,
    /// The keys that start a dictation, or `None` while no shortcut does.
    key: Option<String>,
    mic_blocked: bool,
    mic_missing: bool,
    mic: String,
    /// Speech runs on another device.
    speech_elsewhere: bool,
    /// The model in use, or `None` while none is on this computer.
    model: Option<String>,
    /// The model could not be loaded, and where that is fixed.
    model_failed: Option<Place>,
    cleanup: bool,
    /// The cleanup model is not on this computer, or its file is damaged.
    cleanup_missing: bool,
    profile: String,
    bar: bool,
    bar_on_top: bool,
}

impl Facts {
    fn step(&self, step: Step) -> (State, String) {
        let on = |value: &str| (State::On, value.to_owned());
        let broken = |fix: Place, value: &str| (State::Broken(fix), value.to_owned());
        let blocked = if trial::on() {
            "Needs permission"
        } else {
            "Blocked. Allow it"
        };
        match step {
            Step::Key if self.keys_blocked => broken(PERMISSIONS, blocked),
            Step::Key if self.key_taken => broken(step.home(), "Used by another app"),
            Step::Key => match &self.key {
                Some(key) => on(key),
                None => (State::Off, "Off".to_owned()),
            },
            Step::Microphone if self.mic_blocked => broken(PERMISSIONS, blocked),
            Step::Microphone if self.mic_missing => broken(step.home(), "Not connected"),
            Step::Microphone => on(&self.mic),
            Step::Model if self.speech_elsewhere => on("On another device"),
            Step::Model => match (&self.model, self.model_failed) {
                (None, _) => broken(step.home(), "None yet"),
                (_, Some(fix)) => broken(fix, "Does not load"),
                (Some(model), None) => on(model),
            },
            Step::Cleanup if !self.cleanup => (State::Off, "Off".to_owned()),
            Step::Cleanup if self.cleanup_missing => broken(step.home(), "Not downloaded"),
            Step::Cleanup => on(&self.profile),
            Step::App if !self.bar => (State::Off, "Bar is off".to_owned()),
            Step::App if self.bar_on_top => on("Bar at the top"),
            Step::App => on("Bar at the bottom"),
        }
    }
}

fn facts(page: &Page, cx: &App) -> Facts {
    let me = page.settings.read(cx);
    let mut facts = Facts {
        cleanup: me.stored_bool("cleanup.llm.enabled"),
        profile: crate::ai_cleanup::profile_label(&me.storage, me.cleanup_profile()),
        bar: me.stored_bool("overlay.enabled"),
        bar_on_top: me.stored_str("overlay.position") == "top",
        ..Facts::default()
    };
    facts.cleanup_missing = me.uses_cleanup_model()
        && me.local_cleanup_allowed()
        && matches!(
            me.ai_status(cx),
            Some(AiStatus::NotDownloaded | AiStatus::Failed)
        );
    if me.ai.is_some() {
        match me.speech_choices(cx) {
            Some(choices) => facts.model = choices.current.map(|(_, name)| short_model(&name)),
            None => facts.speech_elsewhere = true,
        }
    }
    if let Some(dictation) = &page.dictation {
        match dictation.read(cx).blocker(cx) {
            // A device further down the route does the work.
            None => facts.speech_elsewhere |= facts.model.is_none(),
            Some(blocker) if blocker.code == hushpen_core::error::ENGINE_LOAD_FAILED => {
                facts.model_failed = Some(Place::View(if blocker.models_link {
                    View::Models
                } else {
                    View::Devices
                }));
            }
            Some(_) => {}
        }
    }
    if let Some(shortcuts) = &page.shortcuts {
        let shortcuts = shortcuts.read(cx);
        let slot = [Slot::Hold, Slot::HandsFree]
            .into_iter()
            .find(|slot| shortcuts.is_on(*slot));
        facts.keys_blocked = shortcuts.why_off().is_some();
        facts.key_taken = slot.is_some_and(|slot| !shortcuts.is_live(slot));
        facts.key = slot.map(|slot| shortcuts.display(slot));
    }
    facts.mic_blocked =
        me.permissions.as_ref().is_some_and(|permissions| {
            permissions.read(cx).rows(cx).iter().any(|check| {
                check.id == CheckId::Microphone && check.status == Status::NeedsAttention
            })
        });
    let mic = me.mic.read(cx);
    facts.mic_blocked |= mic
        .notice()
        .is_some_and(|notice| notice.code == hushpen_core::error::MIC_PERMISSION);
    facts.mic_blocked &= !trial::microphone_allowed();
    facts.mic_missing = mic.listed() && mic.devices().is_empty();
    facts.mic = if mic.saved() == hushpen_audio::DEFAULT_ID {
        mic.default_name()
            .map_or_else(|| mic.saved_label(), str::to_owned)
    } else {
        mic.saved_label()
    };
    facts
}

/// "TinyASR by Maker" as "TinyASR": the maker is in Models.
fn short_model(name: &str) -> String {
    let model = name.split_once(" by ").map_or(name, |(model, _)| model);
    model.to_owned()
}

/// The card with the path.
pub(super) fn path(page: &Page, cx: &mut App) -> AnyElement {
    let facts = facts(page, cx);
    let read = Step::ALL.map(|step| facts.step(step));
    let stops = Step::ALL.into_iter().enumerate().map(|(index, step)| Stop {
        palette: page.palette,
        settings: page.settings.clone(),
        focus: page.focus[slots::PATH + index].clone(),
        step,
        state: read[index].0,
        value: read[index].1.clone(),
        // Whether the line on each side of the tile is dashed; the ends of the path have none.
        before: (index > 0).then(|| read[index].0 == State::Off),
        after: read.get(index + 1).map(|(next, _)| *next == State::Off),
        compact: !page.wide,
    });
    let frame = ui::group_frame(settings_id("path"), page.palette);
    let fault = Step::ALL
        .into_iter()
        .zip(read.iter())
        .find(|(_, (state, _))| matches!(state, State::Broken(_)))
        .filter(|_| trial::blocked(page.palette.appearance) == Blocked::Line);
    if let Some((step, (state, value))) = fault {
        let steps = div()
            .flex()
            .px(px(space::SM + space::XXS))
            .pt(px(space::MD + space::XXS))
            .pb(px(space::SM))
            .children(stops);
        return frame
            .child(steps)
            .child(ui::line(page.palette))
            .child(fault_line(page.palette, step, *state, value))
            .into_any_element();
    }
    frame
        .flex_row()
        .px(px(space::SM + space::XXS))
        .pt(px(space::MD + space::XXS))
        .pb(px(space::MD))
        .children(stops)
        .into_any_element()
}

/// The line under the path that says which step does not work, with the button that fixes it.
fn fault_line(palette: Palette, step: Step, state: State, value: &str) -> Div {
    let words = match (step, state) {
        (Step::Key, State::Broken(PERMISSIONS)) => {
            "Allow Hushpen to see your shortcut key.".to_owned()
        }
        (Step::Microphone, State::Broken(PERMISSIONS)) => {
            "Allow Hushpen to hear your microphone.".to_owned()
        }
        _ => format!("{}: {}", step.name(), value.to_lowercase()),
    };
    div()
        .flex()
        .items_center()
        .gap(px(ui::ROW_GAP))
        .px(px(size::ROW_PADDING))
        .py(px(space::SM))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_token(BODY)
                .text_color(palette.label)
                .child(words),
        )
        .child(remedy_button(palette, step.remedy(state)))
}

/// A button to look at: the step around it takes the click.
fn remedy_button(palette: Palette, word: &'static str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(size::BUTTON_HEIGHT))
        .px(px(size::BUTTON_PADDING))
        .rounded(px(radius::BUTTON))
        .bg(palette.control)
        .text_token(BUTTON)
        .text_color(palette.label)
        .child(word)
}

/// The room of a tile, and the space a line leaves on each side of it.
const TILE: f32 = 38.0;
const TILE_ROW: f32 = 46.0;
const LINE_GAP: f32 = 30.0;
const LINE: f32 = 1.5;

#[derive(IntoElement)]
struct Stop {
    palette: Palette,
    settings: Entity<Settings>,
    focus: FocusHandle,
    step: Step,
    state: State,
    value: String,
    before: Option<bool>,
    after: Option<bool>,
    compact: bool,
}

impl RenderOnce for Stop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        let id = settings_id(&format!("path.{}", self.step.key()));
        let (at, follow) = motion::pointed(&id, Some(&self.focus), motion::WORD, window, cx);
        let name = self.step.name();
        let broken = matches!(self.state, State::Broken(_));
        let (place, settings) = (self.step.opens(self.state), self.settings);
        let look = trial::blocked(palette.appearance);
        let fault = broken && look != Blocked::Red;
        let word = match broken {
            true if trial::on() => self.step.remedy(self.state),
            true => "Fix it",
            false => "Change",
        };
        // A step with a button says what to do there, so its name stays.
        let at_word = if fault { 0.0 } else { at };
        let short = fault && look == Blocked::Short;
        let button = (fault && look != Blocked::Line)
            .then(|| remedy_button(palette, self.step.remedy(self.state)).mt(px(space::XS)));
        let name_shown = if short {
            format!("{name}: {}", self.value.to_lowercase())
        } else {
            name.to_owned()
        };
        // With no button on the step, its words name the action too.
        let words = match self.state {
            State::Broken(PERMISSIONS) if trial::on() && !fault => {
                format!("{}. Allow it", self.value)
            }
            _ => self.value.clone(),
        };
        let value = div()
            .w_full()
            .text_center()
            .truncate()
            .text_token(if self.compact { SECONDARY } else { BODY })
            .text_color(match self.state {
                State::On => palette.label,
                State::Off => palette.label_secondary,
                State::Broken(_) if fault => palette.label,
                State::Broken(_) => palette.error,
            })
            .child(words);
        let value = (!short).then_some(value);
        div()
            .id(id)
            .test_support()
            .role(Role::Button)
            // The whole name of the step and its value, not the word that fades in.
            .aria_label(format!("{name}: {}", self.value))
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_center()
            .px(px(space::XS))
            .cursor_pointer()
            .on_hover(follow)
            .on_click(move |_: &ClickEvent, _, cx| {
                settings.update(cx, |me, cx| me.open_place(place, cx))
            })
            .children(self.before.map(|dashed| half_line(palette, dashed, true)))
            .children(self.after.map(|dashed| half_line(palette, dashed, false)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(TILE_ROW))
                    .flex_none()
                    .child(tile(palette, self.step, self.state, at)),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .text_center()
                    .text_token(SECONDARY)
                    .child(
                        div()
                            .truncate()
                            .text_color(theme::faded(
                                if short {
                                    palette.label
                                } else {
                                    palette.label_secondary
                                },
                                1.0 - at_word,
                            ))
                            .child(name_shown),
                    )
                    .children((at_word > 0.0).then(|| {
                        div()
                            .absolute()
                            .inset_0()
                            .text_color(theme::faded(palette.label, at_word))
                            .child(word)
                    })),
            )
            .children(value)
            .children(button)
    }
}

fn tile(palette: Palette, step: Step, state: State, at: f32) -> Div {
    let tile = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(TILE))
        .rounded(px(11.0));
    let marked = trial::blocked(palette.appearance) != Blocked::Red;
    // Pointed at, the tile gets as dark as a control with the keyboard focus.
    let (rest, tone) = match state {
        State::On => (palette.tile, palette.label),
        State::Off => (theme::faded(palette.tile, 0.0), palette.label_secondary),
        State::Broken(_) if marked => (palette.tile, palette.label),
        State::Broken(_) => (palette.blocked_tile, palette.error),
    };
    let pointed = match state {
        State::Broken(_) if !marked => palette.blocked_tile_pointed,
        _ => palette.focus(),
    };
    let tile = tile.bg(motion::blend(rest, pointed, at)).child(
        svg()
            .path(step.icon().path())
            .size(px(size::NAV_ICON + space::XXS))
            .text_color(tone),
    );
    if state == State::Off {
        tile.border(px(LINE))
            .border_dashed()
            .border_color(palette.connector)
    } else if marked && matches!(state, State::Broken(_)) {
        tile.relative().child(mark(palette))
    } else {
        tile
    }
}

/// The small red sign at the corner of the tile of a step that cannot work.
fn mark(palette: Palette) -> Div {
    const MARK: f32 = 16.0;
    div()
        .absolute()
        .top(px(-5.0))
        .right(px(-5.0))
        .size(px(MARK + 2.0 * 2.0))
        .rounded_full()
        // A ring in the color of the card cuts the sign out of the tile.
        .bg(palette.group)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(MARK))
                .rounded_full()
                .bg(palette.error_sign)
                .text_token(HEADING)
                .line_height(px(MARK))
                .text_size(px(12.0))
                .text_color(palette.content)
                .child("!"),
        )
}

/// The half of a line between two tiles that lies in the cell of one of them: from the edge of
/// the cell to the tile, `before` it or after it. The half that arrives has the arrow head.
fn half_line(palette: Palette, dashed: bool, before: bool) -> Div {
    /// A dot of a dashed line, and the space after it.
    const DOT: f32 = 3.0;
    let tone = palette.connector;
    let plain = trial::on() && palette.appearance.is_dark();
    // The thin head needs a stronger color than the line to look the same.
    let (head, gap) = if plain {
        (palette.label_secondary, LINE_GAP - space::XS)
    } else {
        (tone, LINE_GAP)
    };
    let line = if plain {
        // A line with no height of its own is not drawn on a screen with one pixel per point.
        let line = div().flex().flex_1().min_w_0().h(px(2.0)).overflow_hidden();
        if dashed {
            // Whole dots, so none is blurred. They count from the middle between the tiles.
            let line = line.gap(px(DOT));
            let line = if before {
                line
            } else {
                line.justify_end().pr(px(DOT))
            };
            line.children((0..40).map(|_| div().flex_none().w(px(DOT)).h_full().bg(tone)))
        } else {
            line.bg(tone)
        }
    } else {
        let line = div()
            .flex_1()
            .h(px(0.0))
            .border_t(px(LINE))
            .border_color(tone);
        if dashed { line.border_dashed() } else { line }
    };
    let half = div()
        .absolute()
        .top(px(0.0))
        .h(px(TILE_ROW))
        .w(relative(0.5))
        .flex()
        .items_center();
    if before {
        half.left_0().pr(px(gap)).child(line).child(
            svg()
                .path(IconName::ChevronRight.path())
                .flex_none()
                .size(px(size::GLYPH))
                .ml(px(-space::SM))
                .text_color(head),
        )
    } else {
        half.right_0().pl(px(LINE_GAP)).child(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn working() -> Facts {
        Facts {
            key: Some("Right Option".into()),
            mic: "MacBook Air Microphone".into(),
            model: Some("TinyASR".into()),
            cleanup: true,
            profile: "Auto".into(),
            bar: true,
            ..Facts::default()
        }
    }

    #[test]
    fn every_step_shows_its_value_and_opens_the_place_that_sets_it() {
        let shown = Step::ALL.map(|step| working().step(step));
        assert!(shown.iter().all(|(state, _)| *state == State::On));
        assert_eq!(
            shown.map(|(_, value)| value),
            [
                "Right Option",
                "MacBook Air Microphone",
                "TinyASR",
                "Auto",
                "Bar at the bottom"
            ]
        );
        assert_eq!(
            Step::ALL.map(|step| step.opens(State::On)),
            [
                Place::Page(SettingsPage::Shortcuts),
                Place::Page(SettingsPage::Sound),
                Place::View(View::Models),
                Place::Page(SettingsPage::Cleanup),
                Place::Page(SettingsPage::Dictation),
            ]
        );
    }

    #[test]
    fn a_step_that_is_off_is_dashed_and_still_opens_its_page() {
        let facts = Facts {
            key: None,
            cleanup: false,
            bar: false,
            ..working()
        };
        for (step, value) in [
            (Step::Key, "Off"),
            (Step::Cleanup, "Off"),
            (Step::App, "Bar is off"),
        ] {
            assert_eq!(facts.step(step), (State::Off, value.to_owned()));
            assert_eq!(step.opens(State::Off), step.home());
        }
    }

    #[test]
    fn a_blocked_step_opens_permissions_and_another_fault_opens_where_it_is_set() {
        let blocked = Facts {
            keys_blocked: true,
            mic_blocked: true,
            ..working()
        };
        for step in [Step::Key, Step::Microphone] {
            let (state, value) = blocked.step(step);
            assert_eq!(value, "Blocked. Allow it");
            assert_eq!(step.opens(state), PERMISSIONS, "{step:?}");
        }
        let broken = Facts {
            key_taken: true,
            mic_missing: true,
            model: None,
            cleanup_missing: true,
            ..working()
        };
        for step in [Step::Key, Step::Microphone, Step::Model, Step::Cleanup] {
            let (state, _) = broken.step(step);
            assert_eq!(state, State::Broken(step.home()), "{step:?}");
            assert_eq!(step.opens(state), step.home(), "{step:?}");
        }
    }

    #[test]
    fn a_model_that_does_not_load_opens_its_fix_unless_another_device_does_the_work() {
        let devices = Place::View(View::Devices);
        let mut facts = Facts {
            model_failed: Some(devices),
            ..working()
        };
        let (state, value) = facts.step(Step::Model);
        assert_eq!(value, "Does not load");
        assert_eq!(Step::Model.opens(state), devices);
        facts.speech_elsewhere = true;
        facts.model = None;
        assert_eq!(facts.step(Step::Model).0, State::On);
    }

    #[test]
    fn a_cleanup_that_is_off_is_not_broken_by_a_missing_model() {
        let facts = Facts {
            cleanup: false,
            cleanup_missing: true,
            ..working()
        };
        assert_eq!(facts.step(Step::Cleanup).0, State::Off);
    }
}
