//! The rows of the Read aloud page of Settings: the voice, its speed and its mix. Talk back shows
//! the same rows, some of them under the hook ids of its own scope.

use super::{Menu, NeuVoice, ReadAloud, weight_position};
use crate::hook;
use crate::theme::{Palette, space};
use crate::tts_host::VoiceModel;
use crate::ui::{self, Kind, Notice};
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, IntoElement, ParentElement, Styled, Window, div, px,
};
use hushpen_core::kokoro::search::{self as voice_search, Query};
use hushpen_core::kokoro::{KokoroVoice, MIX_MAX_VOICES, VOICES};
use hushpen_core::phonon::{self, PhononVoice};
use hushpen_speech::{MAX_SPEED, MIN_SPEED};

/// The last error and the last export, each a row.
pub fn notice_rows(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> Vec<AnyElement> {
    let view = read.read(cx);
    let mut notices = Vec::new();
    if let Some(text) = view.error() {
        notices.push(ui::notice_row(
            palette,
            hook::id(scope, "error"),
            text.to_owned(),
            Notice::Failure,
            None,
        ));
    }
    if let Some(text) = view.info() {
        notices.push(ui::notice_row(
            palette,
            hook::id(scope, "info"),
            text.to_owned(),
            Notice::Info,
            None,
        ));
    }
    notices
}

/// Why the voice model cannot speak, with a way out.
pub fn unavailable_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> Option<AnyElement> {
    let view = read.read(cx);
    let why = view.unavailable()?;
    let needs_model = view.needs_model();
    let (id, label) = match (needs_model, view.updating()) {
        (true, true) => ("models", "Open Models"),
        (true, false) => ("models", "Download in Models"),
        (false, _) => ("retry", "Try Again"),
    };
    let read = read.clone();
    let button = ui::button(
        palette,
        hook::id(scope, id),
        label,
        Kind::Plain,
        Some(&view.focus.models),
        true,
        move |_: &mut Window, cx: &mut App| {
            read.update(cx, |read, cx| {
                if needs_model {
                    read.open_models(cx);
                } else {
                    read.refresh(cx);
                }
            })
        },
    );
    Some(ui::notice_row(
        palette,
        hook::id(scope, "unavailable"),
        why,
        Notice::Alert,
        Some(button.into_any_element()),
    ))
}

/// The button that picks the voice model.
pub fn model_pop_up(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> AnyElement {
    let view = read.read(cx);
    let model = view.model();
    let menu = (view.menu() == Some(Menu::Model)).then(|| model_menu(read, scope, model, view));
    ui::pop_up(
        palette,
        ui::PopUp {
            id: hook::id(scope, "model"),
            label: "Voice model",
            current: model.name().to_owned(),
            enabled: true,
            focus: &view.focus.model,
            menu,
        },
        toggle(read, Menu::Model),
    )
    .into_any_element()
}

/// Why the voice model cannot speak, then the model and its voice.
pub fn voice_rows(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> Vec<AnyElement> {
    let view = read.read(cx);
    let model = view.model();
    let mut rows: Vec<AnyElement> = unavailable_row(palette, read, scope, cx)
        .into_iter()
        .collect();
    rows.push(ui::labeled_row(
        palette,
        hook::id(scope, "model.row"),
        "Voice model",
        Some(model_note(model).to_owned()),
        model_pop_up(palette, read, scope, cx),
    ));
    let open = view.menu() == Some(Menu::Voice);
    let (current, group, menu) = match model {
        VoiceModel::Kokoro => {
            let voice = view.voice();
            let options = &view.focus.options;
            let menu = open.then(|| voice_menu(read, scope, Menu::Voice, voice, &[], options));
            // The rows of the mix are folded, so the voice says that it is mixed.
            let detail = match view.blend().len() {
                0 => voice.group().to_owned(),
                more => format!("Mix of {} voices", more + 1),
            };
            (voice.name(), detail, menu)
        }
        VoiceModel::Phonon => {
            let voice = view.phonon_voice();
            let menu = open.then(|| phonon_menu(read, scope, voice, &view.focus.options));
            (voice.name.to_owned(), voice.group.to_owned(), menu)
        }
        VoiceModel::NeuTts => {
            let voice = view.neutts_voice();
            let menu = open.then(|| neutts_menu(read, scope, &voice, view));
            (voice.name, voice.group, menu)
        }
    };
    rows.push(ui::labeled_row(
        palette,
        hook::id(scope, "voice.row"),
        "Voice",
        Some(group),
        ui::pop_up(
            palette,
            ui::PopUp {
                id: hook::id(scope, "voice"),
                label: "Voice",
                current,
                enabled: true,
                focus: &view.focus.voice,
                menu,
            },
            toggle(read, Menu::Voice),
        ),
    ));
    if model == VoiceModel::NeuTts {
        rows.push(own_voices_row(palette, read, scope, view));
    }
    rows
}

/// The voices the user made: how many there are, and the way to make one or change them.
pub fn own_voices_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    view: &ReadAloud,
) -> AnyElement {
    let (detail, label) = match view.own_voices().len() {
        0 => ("From a short recording".to_owned(), "Clone a Voice"),
        1 => ("1 voice".to_owned(), "Manage Voices"),
        count => (format!("{count} voices"), "Manage Voices"),
    };
    let open = read.clone();
    ui::labeled_row(
        palette,
        hook::id(scope, "own.row"),
        "Your voices",
        Some(detail),
        ui::button(
            palette,
            hook::id(scope, "own"),
            label,
            Kind::Plain,
            Some(&view.focus.own),
            true,
            move |_: &mut Window, cx: &mut App| open.update(cx, |read, cx| read.open_voices(cx)),
        ),
    )
}

/// What sets the chosen voice model apart, in the few words its row has room for.
fn model_note(model: VoiceModel) -> &'static str {
    match model {
        VoiceModel::Kokoro => "Voices can be mixed",
        VoiceModel::Phonon => "Uses less memory",
        VoiceModel::NeuTts => "Can clone a voice",
    }
}

/// What sets the voice models apart, for the menu.
fn model_detail(model: VoiceModel) -> &'static str {
    match model {
        VoiceModel::Kokoro => "Voices can be mixed",
        VoiceModel::Phonon => "Smaller download, uses less memory",
        VoiceModel::NeuTts => "9 languages, can clone a voice",
    }
}

fn model_menu(
    read: &Entity<ReadAloud>,
    scope: &str,
    chosen: VoiceModel,
    view: &ReadAloud,
) -> ui::Menu {
    let close = read.clone();
    let list = ui::Menu::new(hook::id(scope, "model.list"), move |cx| {
        close.update(cx, |read, cx| read.close_menu(cx))
    });
    VoiceModel::ALL
        .into_iter()
        .zip(&view.focus.options)
        .fold(list, |list, (model, focus)| {
            let read = read.clone();
            list.option(
                hook::id(scope, &format!("model.option.{}", model.key())),
                model.name(),
                Some(model_detail(model).to_owned()),
                model == chosen,
                focus,
                move |_, cx| {
                    // Each key is one the setting takes.
                    let _ = read.update(cx, |read, cx| read.set_model(model.key(), cx));
                },
            )
        })
}

fn phonon_menu(
    read: &Entity<ReadAloud>,
    scope: &str,
    chosen: &PhononVoice,
    focus: &[FocusHandle],
) -> ui::Menu {
    let close = read.clone();
    let list = ui::Menu::new(hook::id(scope, "voice.list"), move |cx| {
        close.update(cx, |read, cx| read.close_menu(cx))
    });
    phonon::VOICES
        .iter()
        .zip(focus)
        .enumerate()
        .fold(list, |list, (index, (voice, focus))| {
            let read = read.clone();
            list.option(
                hook::indexed(scope, "voice.option", index),
                voice.name,
                Some(voice.group.to_owned()),
                voice == chosen,
                focus,
                move |_, cx| {
                    // Each id comes from the voices the setter checks against.
                    let _ = read.update(cx, |read, cx| read.set_voice(voice.id, cx));
                },
            )
        })
}

/// The voices the user made, a hairline, then the voices of NeuTTS. The search takes a name or a
/// language.
fn neutts_menu(
    read: &Entity<ReadAloud>,
    scope: &str,
    chosen: &NeuVoice,
    view: &ReadAloud,
) -> ui::Menu {
    let close = read.clone();
    let mut list = ui::Menu::new(hook::id(scope, "voice.list"), move |cx| {
        close.update(cx, |read, cx| read.close_menu(cx))
    });
    let own = view.own_voices().len();
    let voices = view.neutts_voices();
    for (index, (voice, focus)) in voices.into_iter().zip(&view.focus.options).enumerate() {
        let read = read.clone();
        let found = format!("{} {}", voice.name, voice.group).to_lowercase();
        let selected = voice.id == chosen.id;
        let id = voice.id;
        list = list
            .option(
                hook::indexed(scope, "voice.option", index),
                voice.name,
                Some(voice.group),
                selected,
                focus,
                move |_, cx| {
                    // Each id comes from the voices the setter checks against.
                    let _ = read.update(cx, |read, cx| read.set_voice(&id, cx));
                },
            )
            .keep(move |query| found.contains(&query.trim().to_lowercase()));
        if index + 1 == own {
            list = list.separator();
        }
    }
    list
}

/// The mix of Kokoro voices: the weight of the voice, each voice mixed in with its weight, and
/// Add Voice. The other models have none.
pub fn blend_rows(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> Vec<AnyElement> {
    let view = read.read(cx);
    let mut rows = Vec::new();
    if view.model() != VoiceModel::Kokoro {
        return rows;
    }
    let voice = view.voice();
    let blend = view.blend();
    let shares = view.mix().map(|mix| mix.parts);
    let share_of = |of: &KokoroVoice| {
        shares
            .as_ref()
            .and_then(|parts| parts.iter().find(|(each, _)| *each == of))
            .map_or(100, |(_, share)| *share)
    };
    if !blend.is_empty() {
        let weight = view.weight();
        rows.push(ui::slider_row(
            palette,
            &format!("{} is {}%", voice.name(), share_of(voice)),
            ui::Slider {
                id: hook::id(scope, "weight"),
                label: "Amount",
                position: weight_position(weight),
                reading: format!("{weight}"),
                focus: &view.focus.weight,
            },
            set_weight(read, None),
        ));
    }
    for (index, (each, weight)) in blend.iter().enumerate() {
        let Some([pick, slider, remove]) = view.focus.blend.get(index) else {
            break;
        };
        let taken: Vec<&KokoroVoice> = std::iter::once(voice)
            .chain(
                blend
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| *at != index)
                    .map(|(_, (other, _))| *other),
            )
            .collect();
        let menu = (view.menu() == Some(Menu::Blend(index))).then(|| {
            voice_menu(
                read,
                scope,
                Menu::Blend(index),
                each,
                &taken,
                &view.focus.options,
            )
        });
        let remover = {
            let read = read.clone();
            move |_: &mut Window, cx: &mut App| {
                // The index comes from the blend this row shows.
                let _ = read.update(cx, |read, cx| read.remove_blend_voice(index, cx));
            }
        };
        // Two controls in one row share a width of their own, so both fit beside the name.
        let controls = ui::same_width(None, || {
            div()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .child(ui::pop_up(
                    palette,
                    ui::PopUp {
                        id: hook::indexed(scope, "blend", index),
                        label: "Mix with",
                        current: each.name(),
                        enabled: true,
                        focus: pick,
                        menu,
                    },
                    toggle(read, Menu::Blend(index)),
                ))
                .child(ui::button(
                    palette,
                    hook::indexed(scope, "blendRemove", index),
                    "Remove",
                    Kind::Plain,
                    Some(remove),
                    true,
                    remover,
                ))
        });
        rows.push(ui::labeled_row(
            palette,
            hook::indexed(scope, "blend.row", index),
            "Mix with",
            Some(each.group().to_owned()),
            controls,
        ));
        rows.push(ui::slider_row(
            palette,
            &format!("{} is {}%", each.name(), share_of(each)),
            ui::Slider {
                id: hook::indexed(scope, "blendWeight", index),
                label: "Amount",
                position: weight_position(*weight),
                reading: format!("{weight}"),
                focus: slider,
            },
            set_weight(read, Some(index)),
        ));
    }
    let more = MIX_MAX_VOICES - 1 - blend.len();
    let add = {
        let read = read.clone();
        move |_: &mut Window, cx: &mut App| {
            // The button is off while the blend is full.
            let _ = read.update(cx, |read, cx| read.add_blend_voice(cx));
        }
    };
    rows.push(ui::labeled_row(
        palette,
        hook::id(scope, "add.row"),
        "Mix voices",
        Some(match more {
            0 => format!("{MIX_MAX_VOICES} voices is the most"),
            1 => "1 more fits".to_owned(),
            _ => format!("{more} more fit"),
        }),
        ui::button(
            palette,
            hook::id(scope, "add"),
            "Add Voice",
            Kind::Plain,
            Some(&view.focus.add),
            more > 0,
            add,
        ),
    ));
    rows
}

/// The Speed slider.
pub fn speed_row(palette: Palette, read: &Entity<ReadAloud>, scope: &str, cx: &App) -> AnyElement {
    let view = read.read(cx);
    let speed = view.speed();
    let slider = {
        let read = read.clone();
        move |fraction: f32, cx: &mut App| {
            let speed = MIN_SPEED + fraction * (MAX_SPEED - MIN_SPEED);
            // Every value of the slider is a speed the setting takes.
            let _ = read.update(cx, |read, cx| read.set_speed(speed, cx));
        }
    };
    ui::slider_row(
        palette,
        "",
        ui::Slider {
            id: hook::id(scope, "speed"),
            label: "Speed",
            position: (speed - MIN_SPEED) / (MAX_SPEED - MIN_SPEED),
            // The setting keeps a twentieth, so two decimals show it whole.
            reading: format!("{speed:.2}\u{d7}"),
            focus: &view.focus.speed,
        },
        slider,
    )
}

/// Preview: a short sentence with the voice and the speed as they are set.
pub fn preview_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> AnyElement {
    let words = ["Preview", "Reads a short sample", "Preview"];
    sample_row(palette, read, scope, words, cx)
}

/// The same for Talk back, where each voice has a button of its own: only mixed voices need it.
pub fn mix_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> Option<AnyElement> {
    let view = read.read(cx);
    let mixed = view.model() == VoiceModel::Kokoro && !view.blend().is_empty();
    let words = ["Hear the mix", "A short sentence", "Play"];
    mixed.then(|| sample_row(palette, read, scope, words, cx))
}

/// A row that plays a sample: its name, what it does, and the word on its button.
fn sample_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    [name, about, button]: [&'static str; 3],
    cx: &App,
) -> AnyElement {
    let view = read.read(cx);
    let previewing = view.previewing();
    let starting = previewing && view.starting();
    let press = {
        let read = read.clone();
        move |_: &mut Window, cx: &mut App| {
            // A refusal shows in the error line.
            let _ = read.update(cx, |read, cx| read.preview(cx));
        }
    };
    ui::labeled_row(
        palette,
        hook::id(scope, "preview.row"),
        name,
        Some(if starting {
            "Starting\u{2026}".to_owned()
        } else if previewing {
            "Playing\u{2026}".to_owned()
        } else {
            about.to_owned()
        }),
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .children(starting.then(|| ui::waiting(palette, hook::id(scope, "preview.starting"))))
            .child(ui::button(
                palette,
                hook::id(scope, "preview"),
                if previewing { "Stop" } else { button },
                Kind::Plain,
                Some(&view.focus.preview),
                view.unavailable().is_none(),
                press,
            )),
    )
}

fn toggle(read: &Entity<ReadAloud>, menu: Menu) -> impl Fn(&mut Window, &mut App) + 'static {
    let read = read.clone();
    move |_: &mut Window, cx: &mut App| read.update(cx, |read, cx| read.toggle_menu(menu, cx))
}

fn set_weight(read: &Entity<ReadAloud>, index: Option<usize>) -> impl Fn(f32, &mut App) + 'static {
    let read = read.clone();
    move |position: f32, cx: &mut App| {
        read.update(cx, |read, cx| read.set_weight_position(index, position, cx))
    }
}

/// Every Kokoro voice but the `taken` ones, US then British with a hairline between, best grade
/// first, each with its grade. The search takes grade and tag tokens (`kokoro::search`).
/// `chosen` has the check.
fn voice_menu(
    read: &Entity<ReadAloud>,
    scope: &str,
    menu: Menu,
    chosen: &KokoroVoice,
    taken: &[&KokoroVoice],
    focus: &[FocusHandle],
) -> ui::Menu {
    let name = match menu {
        Menu::Blend(_) => "blend",
        _ => "voice",
    };
    let close = read.clone();
    let mut list = ui::Menu::new(hook::id(scope, &format!("{name}.list")), move |cx| {
        close.update(cx, |read, cx| read.close_menu(cx))
    })
    .search_help(voice_search::PLACEHOLDER, voice_search::HINT);
    let offered = voice_search::by_grade(VOICES.iter().filter(|each| !taken.contains(each)));
    for (index, (voice, focus)) in offered.iter().zip(focus).enumerate() {
        let read = read.clone();
        let id = voice.id;
        list = list.option(
            hook::indexed(scope, &format!("{name}.option"), index),
            voice.name(),
            Some(voice.group().to_owned()),
            *voice == chosen,
            focus,
            move |_, cx| {
                // Each id comes from the voices the setters check against.
                let _ = read.update(cx, |read, cx| match menu {
                    Menu::Blend(at) => read.set_blend_voice(at, id, cx),
                    _ => read.set_voice(id, cx),
                });
            },
        );
        if !voice.grade.is_empty() {
            list = list.badge(voice.grade);
        }
        let voice: &'static KokoroVoice = voice;
        list = list.keep(move |query| Query::parse(query).matches(voice));
        if offered
            .get(index + 1)
            .is_some_and(|next| next.language() != voice.language())
        {
            list = list.separator();
        }
    }
    list
}
