//! The Read aloud side of the Manual view: the text, the voice options, and Play and Export.
//! The voice rows also make the Read aloud page of Settings, under the hook ids of its scope.

use super::{Menu, NeuVoice, ReadAloud, weight_position};
use crate::hook;
use crate::theme::{self, Palette, radius, size, space};
use crate::tts_host::VoiceModel;
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::input::Textarea;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::kokoro::search::{self as voice_search, Query};
use hushpen_core::kokoro::{KokoroVoice, MIX_MAX_VOICES, VOICES};
use hushpen_core::phonon::{self, PhononVoice};
use hushpen_speech::{MAX_SPEED, MIN_SPEED};

/// The hook scope of the Manual view.
const SCOPE: &str = "read";

pub fn render(read: &Entity<ReadAloud>, cx: &mut App) -> impl IntoElement + use<> {
    let palette = theme::palette(cx);
    let mut rows = voice_rows(palette, read, SCOPE, cx);
    rows.push(speed_row(palette, read, SCOPE, cx));
    let mut advanced = blend_rows(palette, read, SCOPE, cx);
    advanced.push(format_row(palette, read, cx));
    let toggle = read.clone();
    let view = read.read(cx);
    let advanced = ui::advanced(
        palette,
        hook::id(SCOPE, "advanced"),
        view.advanced_open(),
        &view.focus.advanced,
        advanced,
        move |cx| toggle.update(cx, |read, cx| read.toggle_advanced(cx)),
    );
    let mut page = div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(ui::section(
            palette,
            text_group(palette, read, cx),
            Some((
                hook::id(SCOPE, "text.footer"),
                "Plain text or Markdown, up to 1 MB. Speech starts after the first sentence."
                    .to_owned(),
            )),
        ))
        .child(ui::titled_section(
            palette,
            hook::id(SCOPE, "voice.heading"),
            "Voice",
            ui::group(hook::id(SCOPE, "voice.group"), palette, rows),
            None,
        ));
    let notices = notice_rows(palette, read, SCOPE, cx);
    if !notices.is_empty() {
        page = page.child(ui::group(hook::id(SCOPE, "notices"), palette, notices));
    }
    // The same gap above Advanced as on the pages of Settings.
    page.child(div().pt(px(space::XXL - space::MD)).child(advanced))
}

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

/// Playback controls, the text area, then the size of the text and Open Text File.
fn text_group(palette: Palette, read: &Entity<ReadAloud>, cx: &App) -> impl IntoElement {
    let view = read.read(cx);
    let chars = view.text.read(cx).value().chars().count();
    let open = {
        let read = read.clone();
        move |_: &mut Window, cx: &mut App| {
            // A refusal is the picker being open already.
            let _ = read.update(cx, |read, cx| read.choose_text_file(cx));
        }
    };
    let area = div()
        .id(hook::id(SCOPE, "text"))
        .test_support()
        .p(px(size::ROW_PADDING))
        .child(
            Textarea::new(&view.text)
                .aria_label("Text to read aloud")
                .h(px(size::TEXT_AREA_HEIGHT))
                .bg(palette.control)
                .rounded(px(radius::BUTTON))
                .border_color(gpui_kit::transparent_black()),
        )
        .into_any_element();
    let count = if chars == 1 {
        "1 character".to_owned()
    } else {
        format!("{chars} characters")
    };
    let footer = ui::labeled_row(
        palette,
        hook::id(SCOPE, "file"),
        count,
        None,
        ui::button(
            palette,
            hook::id(SCOPE, "open"),
            "Open Text File\u{2026}",
            Kind::Plain,
            Some(&view.focus.open),
            !view.choosing(),
            open,
        ),
    );
    ui::group(
        hook::id(SCOPE, "text.group"),
        palette,
        vec![actions_row(palette, read, cx), area, footer],
    )
}

/// Why the voice model cannot speak, with a way out, then the model and its voice.
pub fn voice_rows(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    cx: &App,
) -> Vec<AnyElement> {
    let view = read.read(cx);
    let mut rows = Vec::new();
    if let Some(why) = view.unavailable() {
        let needs_model = view.needs_model();
        let (id, label) = match (needs_model, view.updating()) {
            (true, true) => ("models", "Open Models"),
            (true, false) => ("models", "Download in Models"),
            (false, _) => ("retry", "Try Again"),
        };
        let button = {
            let read = read.clone();
            ui::button(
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
            )
        };
        rows.push(ui::notice_row(
            palette,
            hook::id(scope, "unavailable"),
            why,
            Notice::Alert,
            Some(button.into_any_element()),
        ));
    }
    let model = view.model();
    let menu = (view.menu() == Some(Menu::Model)).then(|| model_menu(read, scope, model, view));
    rows.push(ui::labeled_row(
        palette,
        hook::id(scope, "model.row"),
        "Voice model",
        Some(model_detail(model).to_owned()),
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
        ),
    ));
    let open = view.menu() == Some(Menu::Voice);
    let (current, group, menu) = match model {
        VoiceModel::Kokoro => {
            let voice = view.voice();
            let options = &view.focus.options;
            let menu = open.then(|| voice_menu(read, scope, Menu::Voice, voice, &[], options));
            // The rows of the mix sit under Advanced, so the voice says that it is mixed.
            let detail = match view.mix().filter(|_| !view.blend().is_empty()) {
                Some(mix) => {
                    let parts: Vec<_> = mix
                        .parts
                        .iter()
                        .map(|(each, share)| format!("{} {share}%", each.name()))
                        .collect();
                    format!("Mixed: {}", parts.join(", "))
                }
                None => voice.group().to_owned(),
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
fn own_voices_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    scope: &str,
    view: &ReadAloud,
) -> AnyElement {
    let (detail, label) = match view.own_voices().len() {
        0 => (
            "Make a voice from a short recording".to_owned(),
            "Clone a Voice\u{2026}",
        ),
        1 => ("1 voice".to_owned(), "Manage Voices\u{2026}"),
        count => (format!("{count} voices"), "Manage Voices\u{2026}"),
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

/// What sets the voice models apart, in one line.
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
            &format!("{} is {}% of the voice", voice.name(), share_of(voice)),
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
        let controls = div()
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
            ));
        rows.push(ui::labeled_row(
            palette,
            hook::indexed(scope, "blend.row", index),
            "Mix with",
            Some(each.group().to_owned()),
            controls,
        ));
        rows.push(ui::slider_row(
            palette,
            &format!("{} is {}% of the voice", each.name(), share_of(each)),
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
            0 => format!("{MIX_MAX_VOICES} voices is the most a mix can have"),
            1 => "You can add 1 more voice".to_owned(),
            _ => format!("You can add {more} more voices"),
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
        "How fast the voice reads",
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
    let view = read.read(cx);
    let previewing = view.previewing();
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
        "Preview",
        Some(if previewing {
            "Playing\u{2026}".to_owned()
        } else {
            "Reads a short sample with this voice and speed".to_owned()
        }),
        ui::button(
            palette,
            hook::id(scope, "preview"),
            if previewing { "Stop" } else { "Preview" },
            Kind::Plain,
            Some(&view.focus.preview),
            view.unavailable().is_none(),
            press,
        ),
    )
}

fn format_row(palette: Palette, read: &Entity<ReadAloud>, cx: &App) -> AnyElement {
    let view = read.read(cx);
    let menu = (view.menu() == Some(Menu::Format)).then(|| {
        let close = read.clone();
        let choose = read.clone();
        ui::Menu::new(hook::id(SCOPE, "format.list"), move |cx| {
            close.update(cx, |read, cx| read.close_menu(cx))
        })
        .option(
            hook::indexed(SCOPE, "format.option", 0),
            "WAV",
            Some("16-bit, 24 kHz, mono".to_owned()),
            true,
            &view.focus.options[0],
            move |_, cx| {
                // WAV is a format the setting takes.
                let _ = choose.update(cx, |read, cx| read.set_format("wav", cx));
            },
        )
    });
    ui::labeled_row(
        palette,
        hook::id(SCOPE, "format.row"),
        "Format",
        Some("The file type Export Audio saves".to_owned()),
        ui::pop_up(
            palette,
            ui::PopUp {
                id: hook::id(SCOPE, "format"),
                label: "Format",
                current: view.format().to_uppercase(),
                enabled: true,
                focus: &view.focus.format,
                menu,
            },
            toggle(read, Menu::Format),
        ),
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

/// What is happening, the progress of long text, then Export Audio and Play or Stop.
fn actions_row(palette: Palette, read: &Entity<ReadAloud>, cx: &App) -> AnyElement {
    let view = read.read(cx);
    let playing = view.playing();
    let progress = view.progress();
    let status = match (progress, playing) {
        (Some((done, total)), _) if total > 0 => format!("Reading part {done} of {total}"),
        (Some(_), _) => "Starting\u{2026}".to_owned(),
        (None, true) => "Playing".to_owned(),
        (None, false) => "Ready".to_owned(),
    };
    let enabled = view.unavailable().is_none();
    let export = {
        let read = read.clone();
        move |_: &mut Window, cx: &mut App| {
            // A refusal shows in the error line.
            let _ = read.update(cx, |read, cx| read.export(cx));
        }
    };
    let play = {
        let read = read.clone();
        move |_: &mut Window, cx: &mut App| {
            // A refusal shows in the error line.
            let _ = read.update(cx, |read, cx| {
                if playing {
                    read.stop(cx);
                    Ok(())
                } else {
                    read.play(cx)
                }
            });
        }
    };
    let fraction = progress
        .filter(|(_, total)| *total > 0)
        .map(|(done, total)| done as f32 / total as f32);
    ui::row(palette)
        .id(hook::id(SCOPE, "status.row"))
        .test_support()
        .child(
            ui::title(palette)
                .id(hook::id(SCOPE, "status"))
                .test_support()
                .aria_label(status.clone())
                .flex_1()
                .min_w_0()
                .child(status),
        )
        .children(fraction.map(|fraction| {
            div()
                .id(hook::id(SCOPE, "progress"))
                .test_support()
                .flex_none()
                .w(px(size::QUEUE_PROGRESS_WIDTH))
                .child(ui::track(palette, fraction))
        }))
        .child(ui::button(
            palette,
            hook::id(SCOPE, "export"),
            "Export Audio\u{2026}",
            Kind::Plain,
            Some(&view.focus.export),
            enabled && !view.exporting() && !view.choosing(),
            export,
        ))
        .child(ui::button(
            palette,
            hook::id(SCOPE, "play"),
            if playing { "Stop" } else { "Play" },
            Kind::Default,
            Some(&view.focus.play),
            enabled,
            play,
        ))
        .into_any_element()
}
