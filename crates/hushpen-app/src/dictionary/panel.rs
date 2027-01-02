//! The Dictionary view: one group with the form on top and a row for each entry, then the word
//! packs, and the sheet that previews the words of a pack.

use super::{Dictionary, packs};
use crate::theme::{self, Palette, SECONDARY, StyledType, TOOLBAR_TITLE, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Role, StatefulInteractiveElement, Styled, Window, div, px,
};

const EMPTY_TEXT: &str = "No words yet. Add names and terms that Hushpen should get right.";
const SNIPPET_HELP: &str = "For a snippet, put the text in Write as and a name like “snippet signature” in Heard as. Say that name on its own.";

struct RowView {
    id: i64,
    phrase: String,
    heard_as: Option<String>,
}

#[derive(Clone, Copy)]
enum Action {
    Edit,
    Delete,
}

pub fn render(dictionary: &Entity<Dictionary>, cx: &mut App) -> impl IntoElement + use<> {
    let palette = theme::palette(cx);
    let words = ui::same_width(None, || words(palette, dictionary, cx));
    div()
        .flex()
        .flex_col()
        .gap(px(space::XXXL))
        .w_full()
        .child(words)
        .child(packs_section(palette, dictionary, cx))
}

/// The card with the form, the help, and the user's own words.
fn words(palette: Palette, dictionary: &Entity<Dictionary>, cx: &App) -> AnyElement {
    let (rows, focus, message, editing, inputs, submit_focus, cancel_focus) = {
        let view = dictionary.read(cx);
        let rows: Vec<RowView> = view
            .entries()
            .iter()
            .map(|entry| RowView {
                id: entry.id,
                phrase: entry.phrase.clone(),
                heard_as: entry.heard_as.clone(),
            })
            .collect();
        (
            rows,
            view.row_focus.clone(),
            view.message().map(str::to_owned),
            view.editing(),
            (view.phrase_input().clone(), view.heard_input().clone()),
            view.submit_focus.clone(),
            view.cancel_focus.clone(),
        )
    };

    let mut group_rows: Vec<AnyElement> = vec![
        form(
            palette,
            dictionary,
            editing.is_some(),
            inputs,
            &submit_focus,
            &cancel_focus,
        )
        .into_any_element(),
    ];
    // In the size of the other help lines, so the whole sentence fits on one line.
    group_rows.push(
        ui::row(palette)
            .child(ui::icon(palette, IconName::Info))
            .child(
                ui::secondary(palette)
                    .id(hook::id("dictionary", "snippet.help"))
                    .test_support()
                    .role(Role::Status)
                    .aria_label(SNIPPET_HELP)
                    .flex_1()
                    .min_w_0()
                    .child(SNIPPET_HELP),
            )
            .into_any_element(),
    );
    if let Some(message) = message {
        group_rows.push(ui::notice_row(
            palette,
            hook::id("dictionary", "message"),
            message,
            Notice::Alert,
            None,
        ));
    }
    if editing.is_none() {
        let view = dictionary.read(cx);
        let act = |act: fn(&mut Dictionary, &mut Window, &mut gpui_kit::Context<Dictionary>)| {
            let dictionary = dictionary.clone();
            move |window: &mut Window, cx: &mut App| {
                dictionary.update(cx, |me, cx| act(me, window, cx));
            }
        };
        let [correct_focus, use_focus] = &view.correct_focus;
        group_rows.push(
            ui::row(palette)
                .child(ui::named_lines(
                    palette,
                    hook::id("dictionary", "learn.title"),
                    "Add a word from a correction".to_owned(),
                    Some((
                        hook::id("dictionary", "learn.help"),
                        "Fix a word in your last dictation, then Add.".into(),
                    )),
                ))
                .child(ui::button(
                    palette,
                    hook::id("dictionary", "learn"),
                    "Use copied text",
                    Kind::Plain,
                    Some(&view.learn_focus),
                    true,
                    act(Dictionary::learn_from_copy),
                ))
                .child(ui::button(
                    palette,
                    hook::id("dictionary", "correct"),
                    if view.correction.is_some() {
                        "Cancel"
                    } else {
                        "Edit last dictation"
                    },
                    Kind::Plain,
                    Some(correct_focus),
                    true,
                    act(Dictionary::edit_last),
                ))
                .into_any_element(),
        );
        if let Some((input, _)) = &view.correction {
            group_rows.push(
                ui::row(palette)
                    .child(div().flex_1().min_w_0().child(ui::field(
                        palette,
                        hook::id("dictionary", "correction"),
                        "Last dictation",
                        input,
                    )))
                    .child(ui::button(
                        palette,
                        hook::id("dictionary", "correction.use"),
                        "Use correction",
                        Kind::Plain,
                        Some(use_focus),
                        true,
                        act(Dictionary::learn_from_edit),
                    ))
                    .into_any_element(),
            );
        }
    }
    if rows.is_empty() {
        group_rows.push(ui::notice_row(
            palette,
            hook::id("dictionary", "empty"),
            EMPTY_TEXT.to_owned(),
            Notice::Info,
            None,
        ));
    }
    for (index, (row, focus)) in rows.into_iter().zip(focus).enumerate() {
        group_rows.push(entry_row(palette, dictionary, index, row, focus, editing));
    }
    ui::group(hook::id("dictionary", "list"), palette, group_rows).into_any_element()
}

/// The packs section: a heading, one row for each pack with its Preview button and its switch,
/// and one line of help.
fn packs_section(palette: Palette, dictionary: &Entity<Dictionary>, cx: &App) -> AnyElement {
    let view = dictionary.read(cx);
    let rows = packs::all()
        .iter()
        .enumerate()
        .zip(view.pack_focus.clone())
        .map(|((index, pack), [switch_focus, preview_focus])| {
            let on = view.pack_on(pack.id);
            let preview = {
                let dictionary = dictionary.clone();
                move |window: &mut Window, cx: &mut App| {
                    dictionary.update(cx, |me, cx| me.open_preview(index, window, cx));
                }
            };
            let toggle = {
                let dictionary = dictionary.clone();
                let id = pack.id;
                move |_: &mut Window, cx: &mut App| {
                    dictionary.update(cx, |me, cx| me.toggle_pack(id, cx));
                }
            };
            let detail = format!("{} words. {}", pack.words().len(), pack.about);
            ui::row(palette)
                .id(hook::id("dictionary", &format!("pack.{}", pack.id)))
                .test_support()
                .child(ui::named_lines(
                    palette,
                    hook::id("dictionary", &format!("pack.{}.title", pack.id)),
                    pack.name.clone(),
                    Some((
                        hook::id("dictionary", &format!("pack.{}.detail", pack.id)),
                        detail,
                    )),
                ))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .child(ui::button(
                            palette,
                            hook::id("dictionary", &format!("pack.{}.preview", pack.id)),
                            "Preview\u{2026}",
                            Kind::Plain,
                            Some(&preview_focus),
                            true,
                            preview,
                        ))
                        .child(ui::switch(
                            palette,
                            hook::id("dictionary", &format!("pack.{}.switch", pack.id)),
                            "Use this word list",
                            on,
                            true,
                            &switch_focus,
                            toggle,
                        )),
                )
                .into_any_element()
        })
        .collect();
    ui::titled_section(
        palette,
        hook::id("dictionary", "packs.heading"),
        "Word lists",
        ui::group(hook::id("dictionary", "packs"), palette, rows),
        Some((hook::id("dictionary", "packs.help"), PACKS_HELP.to_owned())),
    )
}

const PACKS_HELP: &str =
    "Hushpen uses these lists together with your own words. Your own words come first.";

/// The sheet with the words of one pack, or nothing while no preview is open. It comes in like
/// every sheet: the scrim fades in, and the sheet fades in and rises a few pixels into place.
pub fn preview_sheet(
    dictionary: &Entity<Dictionary>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let pack = dictionary.read(cx).preview()?;
    let arrival = motion::enter(
        hook::id("dictionary", "preview.arrival"),
        motion::BASE,
        window,
        cx,
    );
    let place = ui::scroll_handle(hook::id("dictionary", "preview.place"), window, cx);
    let palette = theme::palette(cx);
    let close = {
        let dictionary = dictionary.clone();
        move |window: &mut Window, cx: &mut App| {
            dictionary.update(cx, |me, cx| me.close_preview(window, cx));
        }
    };
    let on_key = {
        let close = close.clone();
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() == "escape" {
                close(window, cx);
                cx.stop_propagation();
            }
        }
    };
    let view = dictionary.read(cx);
    let words = pack.words();
    let rows: Vec<AnyElement> = words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let heard = pack.heard_as(word);
            let detail = (!heard.is_empty()).then(|| {
                let heard: Vec<String> = heard
                    .iter()
                    .map(|heard| format!("\u{201c}{heard}\u{201d}"))
                    .collect();
                (
                    hook::indexed("dictionary", "preview.detail", index),
                    format!("Replaces {}", heard.join(", ")),
                )
            });
            ui::row(palette)
                .id(hook::indexed("dictionary", "preview.word", index))
                .test_support()
                .child(ui::named_lines(
                    palette,
                    hook::indexed("dictionary", "preview.name", index),
                    (*word).to_owned(),
                    detail,
                ))
                .into_any_element()
        })
        .collect();
    let line = format!("{} words. {}", words.len(), pack.about);
    let header = div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(hook::id("dictionary", "preview.title"))
                .test_support()
                .role(Role::Heading)
                .aria_label(pack.name.clone())
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .truncate_tight()
                .child(pack.name.clone()),
        )
        .child(
            div()
                .id(hook::id("dictionary", "preview.line"))
                .test_support()
                .aria_label(line.clone())
                .text_token(SECONDARY)
                .text_color(palette.label_secondary)
                .truncate()
                .child(line),
        );
    // A long list scrolls with the middle of the sheet (`preview.scroll`).
    let mut scroll = div()
        .id(hook::id("dictionary", "preview.rows"))
        .flex()
        .flex_col();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            scroll = scroll.child(ui::line(palette));
        }
        scroll = scroll.child(row);
    }
    let list = ui::group_frame(hook::id("dictionary", "preview.list"), palette).child(scroll);
    let sheet = ui::Sheet {
        id: hook::id("dictionary", "preview"),
        scrim: hook::id("dictionary", "preview.scrim"),
        label: pack.name.clone().into(),
        header: header.into_any_element(),
        body: vec![list.into_any_element()],
        scroll: place,
        footer: div()
            .flex()
            .justify_end()
            .child(ui::button(
                palette,
                hook::id("dictionary", "preview.done"),
                "Done",
                Kind::Default,
                Some(&view.sheet_done),
                true,
                close,
            ))
            .into_any_element(),
    };
    Some(ui::sheet(palette, sheet, &view.sheet_trap, arrival, on_key))
}

fn form(
    palette: Palette,
    dictionary: &Entity<Dictionary>,
    editing: bool,
    (phrase, heard): (Entity<InputState>, Entity<InputState>),
    submit_focus: &FocusHandle,
    cancel_focus: &FocusHandle,
) -> impl IntoElement + use<> {
    let submit = {
        let dictionary = dictionary.clone();
        // A refusal shows in the message row.
        move |window: &mut Window, cx: &mut App| {
            let _ = dictionary.update(cx, |dictionary, cx| dictionary.submit(window, cx));
        }
    };
    let cancel = {
        let dictionary = dictionary.clone();
        move |window: &mut Window, cx: &mut App| {
            dictionary.update(cx, |dictionary, cx| dictionary.cancel_edit(window, cx));
        }
    };
    let mut buttons = div().flex_none().flex().items_center().gap(px(space::SM));
    if editing {
        buttons = buttons.child(ui::button(
            palette,
            hook::id("dictionary", "cancel"),
            "Cancel",
            Kind::Plain,
            Some(cancel_focus),
            true,
            cancel,
        ));
    }
    let buttons = buttons.child(ui::button(
        palette,
        hook::id("dictionary", "submit"),
        if editing { "Save" } else { "Add" },
        Kind::Default,
        Some(submit_focus),
        true,
        submit,
    ));
    ui::row(palette)
        .id(hook::id("dictionary", "form"))
        .test_support()
        .gap(px(space::SM))
        .child(div().flex_1().min_w_0().child(ui::field(
            palette,
            hook::id("dictionary", "phrase"),
            "Write as",
            &phrase,
        )))
        .child(div().flex_1().min_w_0().child(ui::field(
            palette,
            hook::id("dictionary", "heard"),
            "Heard as (optional)",
            &heard,
        )))
        .child(buttons)
}

fn entry_row(
    palette: Palette,
    dictionary: &Entity<Dictionary>,
    index: usize,
    row: RowView,
    focus: [FocusHandle; 2],
    editing: Option<i64>,
) -> AnyElement {
    let [edit_focus, delete_focus] = focus;
    let detail = match &row.heard_as {
        Some(heard) => format!("Heard as \u{201c}{heard}\u{201d}"),
        None => "Word".to_owned(),
    };
    let controls = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(row_button(
            palette,
            dictionary,
            index,
            row.id,
            Action::Edit,
            "Edit",
            &edit_focus,
        ))
        .child(row_button(
            palette,
            dictionary,
            index,
            row.id,
            Action::Delete,
            "Delete",
            &delete_focus,
        ));
    let mut container = ui::row(palette)
        .id(hook::indexed("dictionary", "row", index))
        .test_support();
    let selected = editing == Some(row.id);
    if selected {
        container = container.bg(palette.selection);
    }
    container
        .child(ui::named_lines(
            palette.in_row(selected),
            hook::indexed("dictionary", "name", index),
            row.phrase,
            Some((hook::indexed("dictionary", "detail", index), detail)),
        ))
        .child(controls)
        .into_any_element()
}

fn row_button(
    palette: Palette,
    dictionary: &Entity<Dictionary>,
    index: usize,
    id: i64,
    action: Action,
    label: &'static str,
    focus: &FocusHandle,
) -> impl IntoElement + use<> {
    let press = {
        let dictionary = dictionary.clone();
        move |window: &mut Window, cx: &mut App| {
            let _ = dictionary.update(cx, |dictionary, cx| match action {
                Action::Edit => dictionary.start_edit(id, window, cx),
                Action::Delete => dictionary.remove(id, cx),
            });
        }
    };
    let element = match action {
        Action::Edit => hook::indexed("dictionary", "edit", index),
        Action::Delete => hook::indexed("dictionary", "delete", index),
    };
    ui::button(
        palette,
        element,
        label,
        Kind::Plain,
        Some(focus),
        true,
        press,
    )
}
