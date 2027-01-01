//! The voices sheet, drawn over the window like the other sheets. The list page has each voice the
//! user made with a sample, rename, delete, and Use; the add page has the recording, the words in
//! it, and the name. Tab stays inside the sheet, Esc and Done close it, and focus goes back to the
//! control that opened it.

use super::{Page, VoiceLibrary, Work, detail, take_detail};
use crate::models::ModelState;
use crate::models::panel::format_size;
use crate::theme::{self, Palette, SECONDARY, StyledType, TOOLBAR_TITLE, radius, size, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::language;
use hushpen_core::neutts::LANGUAGES;
use hushpen_store::voices::VoiceEntry;

/// The width of the last place in a voice row: Use, or the words In use.
const CHOOSE_WIDTH: f32 = 64.0;

/// The icon buttons of a voice row: Play, Rename, and Delete.
const ICON_SLOTS: usize = 3;

fn id(name: &str) -> SharedString {
    hook::id("voices", name)
}

/// The sheet, or nothing while it is closed.
pub fn render(
    library: &Entity<VoiceLibrary>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let page = library.read(cx).page()?;
    let arrival = motion::enter(id("sheet.arrival"), motion::BASE, window, cx);
    let scroll = ui::scroll_handle(id("sheet.place"), window, cx);
    let palette = theme::palette(cx);
    let close = act(library, VoiceLibrary::close);
    let on_key = {
        let close = act(library, VoiceLibrary::close);
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() == "escape" {
                close(window, cx);
                cx.stop_propagation();
            }
        }
    };
    let me = library.read(cx);
    let (title, line, body) = match page {
        Page::List => (
            "Your Voices",
            "NeuTTS reads aloud with them. They stay on this computer.",
            list_page(palette, library, me, cx),
        ),
        Page::Add => (
            "Clone a Voice",
            "Use only a voice you have the right to use. It stays on this computer.",
            add_page(palette, library, me, cx),
        ),
    };
    let sheet = ui::Sheet {
        id: id("sheet"),
        scrim: id("sheet.scrim"),
        label: title.into(),
        header: header(palette, title, line),
        body,
        footer: ui::same_width(None, || footer(palette, library, page, me, close, cx)),
        scroll,
    };
    Some(ui::sheet(palette, sheet, &me.focus.trap, arrival, on_key))
}

/// The title of the page and one line under it.
fn header(palette: Palette, title: &'static str, line: &'static str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(id("sheet.title"))
                .test_support()
                .role(Role::Heading)
                .aria_label(title)
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .truncate_tight()
                .child(title),
        )
        .child(
            div()
                .id(id("sheet.line"))
                .test_support()
                .aria_label(line)
                .text_token(SECONDARY)
                .text_color(palette.label_secondary)
                .child(line),
        )
        .into_any_element()
}

/// Runs `act` on the library when a control is pressed.
fn act(
    library: &Entity<VoiceLibrary>,
    act: impl Fn(&mut VoiceLibrary, &mut Window, &mut Context<VoiceLibrary>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let library = library.clone();
    move |window, cx| library.update(cx, |me, cx| act(me, window, cx))
}

fn notice_row(palette: Palette, text: &str) -> AnyElement {
    ui::notice_row(palette, id("notice"), text.to_owned(), Notice::Alert, None)
}

fn list_page(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    cx: &App,
) -> Vec<AnyElement> {
    let read = me.read.read(cx);
    let used = read.used_own();
    let mut rows: Vec<AnyElement> = read
        .own_voices()
        .iter()
        .enumerate()
        .map(|(index, voice)| {
            if me.renaming() == Some(voice.id.as_str()) {
                ui::same_width(None, || rename_row(palette, library, me, index))
            } else if me.deleting() == Some(voice.id.as_str()) {
                ui::same_width(None, || delete_row(palette, library, me, index, voice))
            } else {
                let view = RowView {
                    index,
                    used: used.as_ref() == Some(&voice.id),
                    playing: read.previewed_voice() == Some(voice.id.as_str()),
                    starting: read.starting(),
                };
                voice_row(palette, library, me, voice, view)
            }
        })
        .collect();
    if rows.is_empty() {
        rows.push(ui::notice_row(
            palette,
            id("empty"),
            "You have not made a voice yet.".to_owned(),
            Notice::Info,
            None,
        ));
    }
    if let Some(notice) = me.notice(cx) {
        rows.push(notice_row(palette, notice));
    }
    vec![ui::group(id("list"), palette, rows).into_any_element()]
}

struct RowView {
    index: usize,
    /// Read aloud reads with this voice.
    used: bool,
    /// Its sample plays.
    playing: bool,
    /// The voice that plays has not made the first sound yet.
    starting: bool,
}

/// Lightest to heaviest: play, rename, delete, then Use or the words In use.
fn voice_row(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    voice: &VoiceEntry,
    view: RowView,
) -> AnyElement {
    let RowView {
        index,
        used,
        playing,
        starting,
    } = view;
    let focus = &me.focus.rows[index];
    let name = &voice.name;
    let on = |run: fn(&mut VoiceLibrary, &str, &mut Window, &mut Context<VoiceLibrary>)| {
        let voice = voice.id.clone();
        act(library, move |me, window, cx| run(me, &voice, window, cx))
    };
    let play = ui::icon_button(
        palette,
        hook::indexed("voices", "play", index),
        if playing {
            IconName::Square
        } else {
            IconName::Play
        },
        if playing {
            format!("Stop {name}")
        } else {
            format!("Play a sample with {name}")
        },
        if playing { "Stop" } else { "Play" },
        &focus.play,
        on(|me, voice, _, cx| me.toggle_sample(voice, cx)),
    );
    let rename = ui::icon_button(
        palette,
        hook::indexed("voices", "rename", index),
        IconName::Pencil,
        format!("Rename {name}"),
        "Rename",
        &focus.rename,
        on(|me, voice, _, cx| me.start_rename(voice, cx)),
    );
    let delete = ui::icon_button(
        palette,
        hook::indexed("voices", "delete", index),
        IconName::Trash,
        format!("Delete {name}"),
        "Delete",
        &focus.delete,
        on(|me, voice, window, cx| {
            me.ask_delete(voice, cx);
            window.focus(&me.focus.cancel, cx);
        }),
    );
    let last = if used {
        ui::value(palette)
            .id(hook::indexed("voices", "used", index))
            .test_support()
            .aria_label("In use")
            .child("In use")
            .into_any_element()
    } else {
        ui::button(
            palette,
            hook::indexed("voices", "use", index),
            "Use",
            Kind::Plain,
            Some(&focus.choose),
            true,
            on(|me, voice, _, cx| {
                // A refusal shows in the notice row.
                let _ = me.choose(voice, cx);
            }),
        )
        .into_any_element()
    };
    ui::row(palette)
        .id(hook::indexed("voices", "row", index))
        .test_support()
        .child(ui::named_lines(
            palette,
            hook::indexed("voices", "name", index),
            name.clone(),
            Some((hook::indexed("voices", "detail", index), detail(voice))),
        ))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .children(
                    (playing && starting)
                        .then(|| ui::waiting(palette, hook::indexed("voices", "starting", index))),
                )
                .child(
                    ui::icon_group(ICON_SLOTS, space::SM)
                        .child(play)
                        .child(rename)
                        .child(delete),
                )
                .child(
                    div()
                        .min_w(px(CHOOSE_WIDTH))
                        .flex()
                        .justify_end()
                        .child(last),
                ),
        )
        .into_any_element()
}

/// Two buttons at the end of a row that asks something: Cancel, then what it asks about.
fn answers(cancel: AnyElement, confirm: AnyElement) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(cancel)
        .child(confirm)
        .into_any_element()
}

/// The row of a voice being renamed: the name field, Cancel, and Save.
fn rename_row(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    index: usize,
) -> AnyElement {
    let cancel = ui::button(
        palette,
        id("rename.cancel"),
        "Cancel",
        Kind::Plain,
        Some(&me.focus.cancel),
        true,
        act(library, move |me, window, cx| {
            me.cancel_rename(cx);
            window.focus(&me.focus.rows[index].rename, cx);
        }),
    );
    let save = ui::button(
        palette,
        id("rename.save"),
        "Save",
        Kind::Default,
        Some(&me.focus.confirm),
        true,
        act(library, |me, window, cx| {
            // A refusal shows in the notice row.
            let _ = me.save_rename(Some(window), cx);
        }),
    );
    ui::row(palette)
        .id(hook::indexed("voices", "row", index))
        .test_support()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(ui::field(palette, id("rename"), "Name", &me.rename)),
        )
        .child(answers(cancel.into_any_element(), save.into_any_element()))
        .into_any_element()
}

/// The row of a voice that asks whether to delete it.
fn delete_row(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    index: usize,
    voice: &VoiceEntry,
) -> AnyElement {
    let cancel = ui::button(
        palette,
        id("delete.cancel"),
        "Cancel",
        Kind::Plain,
        Some(&me.focus.cancel),
        true,
        act(library, move |me, window, cx| {
            me.cancel_delete(cx);
            window.focus(&me.focus.rows[index].delete, cx);
        }),
    );
    let gone = voice.id.clone();
    let delete = ui::button(
        palette,
        id("delete.confirm"),
        "Delete",
        Kind::Default,
        Some(&me.focus.confirm),
        true,
        act(library, move |me, window, cx| {
            if me.delete(&gone, cx).is_ok() {
                window.focus(&me.focus.add, cx);
            }
        }),
    );
    ui::row(palette)
        .id(hook::indexed("voices", "row", index))
        .test_support()
        .child(ui::named_lines(
            palette,
            id("delete.title"),
            format!("Delete \u{201c}{}\u{201d}?", voice.name),
            Some((
                id("delete.detail"),
                "Its recording is deleted too.".to_owned(),
            )),
        ))
        .child(answers(
            cancel.into_any_element(),
            delete.into_any_element(),
        ))
        .into_any_element()
}

fn add_page(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    cx: &App,
) -> Vec<AnyElement> {
    let mut groups = Vec::new();
    let missing = missing_rows(palette, library, me, cx);
    if !missing.is_empty() {
        groups.push(ui::group(id("missing"), palette, missing).into_any_element());
    }
    groups.push(
        ui::group(id("take"), palette, take_rows(palette, library, me, cx)).into_any_element(),
    );
    groups.push(
        ui::group(id("text"), palette, text_rows(palette, library, me, cx)).into_any_element(),
    );
    // Last, beside the button that a refusal answers.
    if let Some(notice) = me.notice(cx) {
        let row = notice_row(palette, notice);
        groups.push(ui::group(id("notices"), palette, vec![row]).into_any_element());
    }
    groups
}

/// A row with a Download button for each model a new voice needs that is not there yet.
fn missing_rows(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    cx: &App,
) -> Vec<AnyElement> {
    let missing = me.missing(cx);
    missing
        .iter()
        .zip(&me.focus.missing)
        .map(|(row, focus)| {
            let model = row.entry.id.clone();
            let detail = match row.state {
                ModelState::Downloading { done, total } => {
                    format!("Downloading {}%", done * 100 / total.max(1))
                }
                ModelState::Verifying => "Checking the download\u{2026}".to_owned(),
                _ => format!("Needed to make a voice, {}", format_size(row.entry.bytes())),
            };
            let idle = matches!(row.state, ModelState::NotDownloaded | ModelState::Failed);
            ui::labeled_row(
                palette,
                id(&format!("missing.{model}.row")),
                row.entry.name.clone(),
                Some(detail),
                ui::button(
                    palette,
                    id(&format!("missing.{model}")),
                    "Download",
                    Kind::Plain,
                    Some(focus),
                    idle,
                    act(library, move |me, _, cx| me.download(&model, cx)),
                ),
            )
        })
        .collect()
}

/// The recording: record or play it, its level while it records, or a file in its place.
fn take_rows(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    cx: &App,
) -> Vec<AnyElement> {
    let focus = &me.focus;
    let work = me.work();
    let recording = matches!(work, Work::Recording { .. });
    let playing = me.playing_clip();
    // Off until a recording exists, rather than missing, so the record button never moves.
    let play = ui::icon_button_enabled(
        palette,
        id("preview"),
        if playing {
            IconName::Square
        } else {
            IconName::Play
        },
        if playing {
            "Stop the recording"
        } else {
            "Play the recording"
        }
        .to_owned(),
        if playing { "Stop" } else { "Play" },
        &focus.play,
        me.clip().is_some() && work == Work::Idle,
        act(library, |me, _, cx| me.toggle_clip(cx)),
    );
    let record = ui::icon_button_enabled(
        palette,
        id("record"),
        if recording {
            IconName::Square
        } else {
            IconName::Mic
        },
        if recording {
            "Stop recording"
        } else {
            "Record your voice"
        }
        .to_owned(),
        if recording { "Stop" } else { "Record" },
        &focus.record,
        me.can_record() && (recording || work == Work::Idle),
        act(library, |me, _, cx| me.toggle_take(cx)),
    );
    let mut rows = vec![
        ui::row(palette)
            .id(id("take.row"))
            .test_support()
            .child(ui::named_lines(
                palette,
                id("take.title"),
                "Recording",
                Some((id("take.detail"), take_detail(work, me.clip()))),
            ))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::SM))
                    .child(record)
                    .child(play),
            )
            .into_any_element(),
    ];
    if recording {
        rows.push(ui::meter_row(palette, "voices", &me.meter(cx), true));
    }
    rows.push(ui::labeled_row(
        palette,
        id("file.row"),
        "Audio file",
        Some("Or use the first seconds of a recording you have".to_owned()),
        ui::button(
            palette,
            id("file"),
            "Choose File\u{2026}",
            Kind::Plain,
            Some(&focus.import),
            work == Work::Idle,
            act(library, |me, _, cx| me.choose_file(cx)),
        ),
    ));
    rows
}

/// What the recording says, its language, and the name of the voice.
fn text_rows(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    me: &VoiceLibrary,
    cx: &App,
) -> Vec<AnyElement> {
    let status = if me.hearing() {
        "Writing down the words\u{2026}"
    } else if me.clip().is_none() && me.writes_words(cx) {
        "Hushpen fills them in after the recording. Check every word"
    } else {
        "Exactly as they are said. They teach the voice how each sound is spoken"
    };
    let words = div()
        .id(id("words"))
        .test_support()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .p(px(size::ROW_PADDING))
        .child(ui::named_lines(
            palette,
            id("words.title"),
            "Words in the recording",
            Some((id("words.detail"), status.to_owned())),
        ))
        .child(
            Textarea::new(&me.words)
                .aria_label("Words in the recording")
                .h(px(size::WORDS_AREA_HEIGHT))
                .bg(palette.control)
                .rounded(px(radius::BUTTON))
                .border_color(gpui_kit::transparent_black()),
        )
        .into_any_element();
    let name_of = |code: &str| language::name(code).unwrap_or_default().to_owned();
    let menu = me.language_open().then(|| {
        let close = library.clone();
        let list = ui::Menu::new(id("language.list"), move |cx| {
            close.update(cx, |me, cx| me.toggle_languages(cx))
        });
        LANGUAGES
            .iter()
            .zip(&me.focus.languages)
            .fold(list, |list, (code, focus)| {
                list.option(
                    id(&format!("language.option.{code}")),
                    name_of(code),
                    None,
                    *code == me.language(),
                    focus,
                    act(library, |me, _, cx| me.set_language(code, cx)),
                )
            })
    });
    let language = ui::labeled_row(
        palette,
        id("language.row"),
        "Language",
        Some("Spoken in the recording and by the voice".to_owned()),
        ui::pop_up(
            palette,
            ui::PopUp {
                id: id("language"),
                label: "Language",
                current: name_of(me.language()),
                enabled: true,
                focus: &me.focus.language,
                menu,
            },
            act(library, |me, _, cx| me.toggle_languages(cx)),
        ),
    );
    let name = ui::field_row(
        palette,
        id("name"),
        "Name",
        "Shown in the Voice menu",
        &me.name,
        None,
    );
    vec![words, language, name]
}

/// The buttons under the page, lightest to heaviest: Clone a Voice and Done on the list, Back (or
/// Cancel, while there is no list to go back to) and Create Voice on the add page.
fn footer(
    palette: Palette,
    library: &Entity<VoiceLibrary>,
    page: Page,
    me: &VoiceLibrary,
    close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let focus = &me.focus;
    let (first, last) = match page {
        Page::List => (
            ui::button(
                palette,
                id("add"),
                "Clone a Voice\u{2026}",
                Kind::Plain,
                Some(&focus.add),
                true,
                act(library, |me, _, cx| me.turn_to(Page::Add, cx)),
            )
            .into_any_element(),
            ui::button(
                palette,
                id("done"),
                "Done",
                Kind::Default,
                Some(&focus.done),
                true,
                close,
            )
            .into_any_element(),
        ),
        Page::Add => {
            let first = me.read.read(cx).own_voices().is_empty();
            (
                ui::button(
                    palette,
                    id("back"),
                    if first { "Cancel" } else { "Back" },
                    Kind::Plain,
                    Some(&focus.back),
                    true,
                    act(library, move |me, window, cx| {
                        if first {
                            me.close(window, cx);
                        } else {
                            me.turn_to(Page::List, cx);
                        }
                    }),
                )
                .into_any_element(),
                ui::button(
                    palette,
                    id("save"),
                    "Create Voice",
                    Kind::Default,
                    Some(&focus.save),
                    me.can_save(cx),
                    act(library, |me, _, cx| {
                        // A refusal shows in the notice row.
                        let _ = me.save(cx);
                    }),
                )
                .into_any_element(),
            )
        }
    };
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::SM))
        .child(first)
        .child(last)
        .into_any_element()
}
