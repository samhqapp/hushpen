//! The dictation group on the Home view: record button, status, transcript, and language.

use super::{Dictation, Phase};
use crate::hook;
use crate::settings::SettingsPage;
use crate::shell::Shell;
use crate::theme::{self, BODY, Palette, StyledType, size, space};
use crate::ui::{self, Kind, Notice};
use crate::views::View;
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Rgba,
    Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::language;

/// The page where the user fixes what a notice says.
#[derive(Clone, Copy)]
enum Fix {
    Models,
    Cleanup,
}

struct Snapshot {
    phase: Phase,
    /// The cleanup model is loading, so the wait is longer than usual.
    preparing: bool,
    status: String,
    transcript: String,
    /// A failed Command Mode edit has no transcript to wait for: the error says it all.
    show_transcript: bool,
    notice: Option<(String, Option<Fix>)>,
    /// Why the global keys are off, shown as plain information rather than an error.
    keys_notice: Option<String>,
    language_notice: Option<&'static str>,
    can_record: bool,
    language: String,
    detail: String,
    picker_open: bool,
    picker_off: bool,
    codes: Vec<&'static str>,
}

/// Record, what stops it, the transcript and the language: the top of Settings, Dictation.
pub fn render(
    dictation: &Entity<Dictation>,
    shell: &Entity<Shell>,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let view = snapshot(dictation, cx);
    let (record_focus, copy_focus, link_focus, language_focus, option_focus) = {
        let me = dictation.read(cx);
        (
            me.record_focus.clone(),
            me.copy_focus.clone(),
            me.link_focus.clone(),
            me.language_focus.clone(),
            me.option_focus.clone(),
        )
    };

    let palette = theme::palette(cx);
    let mut rows: Vec<AnyElement> =
        vec![header(palette, dictation, &view, &record_focus, &copy_focus).into_any_element()];
    rows.extend(notices(palette, shell, &view, &link_focus));
    if view.show_transcript {
        rows.push(transcript_row(palette, &view).into_any_element());
    }
    rows.push(
        language_row(palette, dictation, &view, &language_focus, &option_focus).into_any_element(),
    );
    if let Some(message) = view.language_notice {
        rows.push(ui::notice_row(
            palette,
            hook::id("home", "language-notice"),
            message.to_owned(),
            Notice::Info,
            Some(open_models(
                palette,
                shell,
                "language-notice.models",
                &link_focus[2],
            )),
        ));
    }
    ui::group(hook::id("home", "dictation"), palette, rows)
}

/// The Record button of the title bar on Home. It says Stop while Hushpen listens.
pub fn record(dictation: &Entity<Dictation>, cx: &App) -> AnyElement {
    let view = snapshot(dictation, cx);
    let focus = &dictation.read(cx).record_focus;
    record_button(theme::palette(cx), dictation, &view, focus).into_any_element()
}

/// What Home shows above the numbers, when there is something to say: why a dictation cannot
/// start or what failed, and the words of the last one with Copy.
pub fn home_rows(
    dictation: &Entity<Dictation>,
    shell: &Entity<Shell>,
    cx: &App,
) -> Vec<AnyElement> {
    let view = snapshot(dictation, cx);
    let palette = theme::palette(cx);
    let me = dictation.read(cx);
    let mut rows = notices(palette, shell, &view, &me.link_focus);
    if view.show_transcript && !view.transcript.is_empty() {
        rows.push(
            ui::row(palette)
                .id(hook::id("home", "transcript"))
                .test_support()
                .role(Role::Paragraph)
                .aria_value(view.transcript.clone())
                .py(px(space::MD))
                .gap(px(space::LG))
                .child(div().flex_1().min_w_0().child(view.transcript.clone()))
                .child(copy_button(palette, dictation, &me.copy_focus))
                .into_any_element(),
        );
    }
    rows
}

/// Why a dictation cannot start, or what the last one failed on, and why the global keys are off.
fn notices(
    palette: Palette,
    shell: &Entity<Shell>,
    view: &Snapshot,
    link_focus: &[FocusHandle; 3],
) -> Vec<AnyElement> {
    let [models_focus, keys_focus, _] = link_focus;
    let mut rows = Vec::new();
    if let Some((message, fix)) = view.notice.clone() {
        rows.push(ui::notice_row(
            palette,
            hook::id("home", "notice"),
            message,
            Notice::Alert,
            fix.map(|fix| match fix {
                Fix::Models => open_models(palette, shell, "notice.models", models_focus),
                Fix::Cleanup => open_settings(
                    palette,
                    shell,
                    "notice.cleanup",
                    "Open Cleanup",
                    SettingsPage::Cleanup,
                    models_focus,
                ),
            }),
        ));
    }
    if let Some(message) = view.keys_notice.clone() {
        // Why the global keys are off is plain information, not an error.
        rows.push(ui::notice_row(
            palette,
            hook::id("home", "keys-notice"),
            message,
            Notice::Info,
            Some(open_settings(
                palette,
                shell,
                "keys-notice.permissions",
                "Open Permissions",
                SettingsPage::Permissions,
                keys_focus,
            )),
        ));
    }
    rows
}

/// The language alone, as a row of a settings group, and the notice when the speech model does
/// not know it. `card` makes it a row of the Quick settings card, with a button at most that wide.
pub(crate) fn language_setting(
    dictation: &Entity<Dictation>,
    card: Option<f32>,
    open_models: impl Fn(&mut App) + 'static,
    cx: &App,
) -> Vec<AnyElement> {
    let view = snapshot(dictation, cx);
    let palette = theme::palette(cx);
    let me = dictation.read(cx);
    let toggle = {
        let dictation = dictation.clone();
        move |cx: &mut App| {
            dictation.update(cx, |me, cx| {
                let _ = me.toggle_picker(cx);
            });
        }
    };
    let button = language_pop_up(dictation, &view, &me.language_focus, &me.option_focus);
    let mut rows = vec![if card.is_some() {
        ui::card_row(
            palette,
            hook::id("home", "language.row"),
            "Language",
            ui::pop_up(palette, button.at_most(card), move |_, cx| toggle(cx)),
        )
    } else {
        ui::menu_row(palette, &view.detail, button, toggle)
    }];
    // An English-only model says so under the title, and has no language to pick.
    if let Some(message) = view.language_notice.filter(|_| !view.picker_off) {
        let open = ui::button(
            palette,
            hook::id("home", "language-notice.models"),
            "Open Models",
            Kind::Plain,
            Some(&me.link_focus[2]),
            true,
            move |_, cx| open_models(cx),
        );
        rows.push(ui::notice_row(
            palette,
            hook::id("home", "language-notice"),
            message.to_owned(),
            Notice::Info,
            Some(open.into_any_element()),
        ));
    }
    rows
}

fn snapshot(dictation: &Entity<Dictation>, cx: &App) -> Snapshot {
    let me = dictation.read(cx);
    let blocker = me.blocker(cx);
    let off = me.picker_off_reason(cx);
    let language = me.language(cx);
    let phase = me.phase(cx);
    let detected = me
        .detected(cx)
        .filter(|code| *code != "und")
        .map(|code| language::label(code).to_owned())
        .filter(|_| phase == Phase::Done);
    let detail = match (off, detected) {
        (Some(reason), _) => reason.to_owned(),
        (None, Some(name)) => format!("Detected: {name}"),
        (None, None) if language == language::AUTO => "Detects the language you speak".into(),
        (None, None) => String::new(),
    };
    let notice = match (me.notice(cx), blocker) {
        _ if !phase.busy()
            && let Some((code, message)) = me.command_needs(cx) =>
        {
            let fix = if code == hushpen_core::error::COMMAND_NEEDS_AI {
                Fix::Cleanup
            } else {
                Fix::Models
            };
            Some((message.to_owned(), Some(fix)))
        }
        (Some(notice), _) if phase != Phase::Listening => Some((notice.message.clone(), None)),
        (_, Some(blocker)) if !phase.busy() => {
            Some((blocker.message, blocker.models_link.then_some(Fix::Models)))
        }
        _ if me.no_microphone(cx) && !phase.busy() => Some((
            "No microphone was found. Connect one to dictate.".into(),
            None,
        )),
        _ => None,
    };
    // Stop stays usable while listening; a start needs a microphone.
    let can_record = me.can_record(cx) && (phase == Phase::Listening || !me.no_microphone(cx));
    let preparing = phase == Phase::Transcribing && me.preparing_ai(cx);
    Snapshot {
        phase,
        preparing,
        status: if preparing {
            "Preparing the AI model".into()
        } else {
            status_text(phase, can_record)
        },
        transcript: me.transcript(cx).to_owned(),
        show_transcript: !(phase == Phase::Failed
            && me.ran_command(cx)
            && me.transcript(cx).is_empty()),
        notice,
        keys_notice: me.keys_notice(cx).map(str::to_owned),
        language_notice: me.language_notice(cx).or(off
            .is_some()
            .then_some("For another language, choose another speech model in Models.")),
        can_record,
        language,
        detail,
        picker_open: me.picker_open(),
        picker_off: off.is_some(),
        codes: me.picker_codes(),
    }
}

fn status_text(phase: Phase, can_record: bool) -> String {
    match phase {
        Phase::Listening => "Listening",
        Phase::Transcribing => "Transcribing",
        Phase::Done => "Done",
        Phase::NoSpeech => "No speech heard",
        Phase::Failed => "Failed",
        Phase::Idle if can_record => "Ready",
        Phase::Idle => "Not ready",
    }
    .into()
}

/// The color of the status word: a status color for ready and failed. Not ready stays neutral;
/// the notice row under it says why.
fn status_tone(palette: Palette, view: &Snapshot) -> Rgba {
    match view.phase {
        Phase::Idle if view.can_record => palette.success,
        Phase::Failed => palette.error,
        _ => palette.label_secondary,
    }
}

fn record_button(
    palette: Palette,
    dictation: &Entity<Dictation>,
    view: &Snapshot,
    focus: &FocusHandle,
) -> impl IntoElement + use<> {
    let listening = view.phase == Phase::Listening;
    let label = if listening { "Stop" } else { "Record" };
    let dictation = dictation.clone();
    let enabled = view.can_record;
    ui::button(
        palette,
        hook::id("home", "record"),
        label,
        Kind::Default,
        enabled.then_some(focus),
        enabled,
        move |_: &mut Window, cx: &mut App| {
            dictation.update(cx, |me, cx| {
                // A refused start shows its reason in the notice row.
                let _ = me.toggle(cx);
            });
        },
    )
}

fn copy_button(
    palette: Palette,
    dictation: &Entity<Dictation>,
    focus: &FocusHandle,
) -> impl IntoElement + use<> {
    let dictation = dictation.clone();
    ui::button(
        palette,
        hook::id("home", "copy"),
        "Copy",
        Kind::Plain,
        Some(focus),
        true,
        move |_: &mut Window, cx: &mut App| {
            dictation.update(cx, |me, cx| {
                let _ = me.copy(cx);
            });
        },
    )
}

fn header(
    palette: Palette,
    dictation: &Entity<Dictation>,
    view: &Snapshot,
    record_focus: &FocusHandle,
    copy_focus: &FocusHandle,
) -> impl IntoElement + use<> {
    ui::icon_row(
        palette,
        IconName::AudioLines,
        ui::title(palette).child("Dictation"),
        None,
    )
    .child(
        ui::value(palette)
            .id(hook::id("home", "status"))
            .test_support()
            .role(Role::Status)
            .aria_label(view.status.clone())
            .text_color(status_tone(palette, view))
            .child(view.status.clone()),
    )
    .children((!view.transcript.is_empty()).then(|| copy_button(palette, dictation, copy_focus)))
    .child(record_button(palette, dictation, view, record_focus))
}

/// The button of a notice whose fix is in Models.
fn open_models(
    palette: Palette,
    shell: &Entity<Shell>,
    id: &str,
    focus: &FocusHandle,
) -> AnyElement {
    let shell = shell.clone();
    ui::button(
        palette,
        hook::id("home", id),
        "Open Models",
        Kind::Plain,
        Some(focus),
        true,
        move |_, cx| {
            shell.update(cx, |shell, cx| shell.select(View::Models, cx));
        },
    )
    .into_any_element()
}

/// The button of a notice whose fix is on a page of Settings.
fn open_settings(
    palette: Palette,
    shell: &Entity<Shell>,
    id: &str,
    label: &'static str,
    page: SettingsPage,
    focus: &FocusHandle,
) -> AnyElement {
    let shell = shell.clone();
    ui::button(
        palette,
        hook::id("home", id),
        label,
        Kind::Plain,
        Some(focus),
        true,
        move |_, cx| shell.update(cx, |shell, cx| shell.open_settings(page, cx)),
    )
    .into_any_element()
}

/// The transcript, or the placeholder that says what happens now. The block is centered in the
/// group, and a long transcript keeps every line centered.
fn transcript_row(palette: Palette, view: &Snapshot) -> impl IntoElement + use<> {
    let empty = view.transcript.is_empty();
    let placeholder = match view.phase {
        Phase::Listening => "Speak now. Stop when you are done.",
        Phase::Transcribing if view.preparing => "Preparing the AI model.",
        Phase::Transcribing => "Transcribing your recording.",
        Phase::NoSpeech => "No speech was heard.",
        Phase::Failed => "Nothing was transcribed.",
        Phase::Idle | Phase::Done => "Your words appear here and are copied to the clipboard.",
    };
    let text: SharedString = if empty {
        placeholder.into()
    } else {
        view.transcript.clone().into()
    };
    div()
        .id(hook::id("home", "transcript"))
        .test_support()
        .role(Role::Paragraph)
        .aria_value(if empty { "" } else { &view.transcript }.to_owned())
        .min_h(px(size::TRANSCRIPT_MIN_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px(px(space::XXL))
        .py(px(space::LG))
        .text_center()
        .text_token(BODY)
        .text_color(if empty {
            palette.label_secondary
        } else {
            palette.label
        })
        // The text is a flex item of the centering row: without a width cap it keeps one line of
        // its full length and the group clips it on both sides.
        .child(div().max_w_full().child(text))
}

fn language_row(
    palette: Palette,
    dictation: &Entity<Dictation>,
    view: &Snapshot,
    focus: &FocusHandle,
    option_focus: &[FocusHandle],
) -> impl IntoElement + use<> {
    let toggle = {
        let dictation = dictation.clone();
        move |_: &mut Window, cx: &mut App| {
            dictation.update(cx, |me, cx| {
                let _ = me.toggle_picker(cx);
            });
        }
    };
    let detail = ui::secondary(palette)
        .id(hook::id("home", "language.detail"))
        .test_support()
        .aria_label(view.detail.clone())
        .child(view.detail.clone());
    ui::icon_row(
        palette,
        IconName::Globe,
        ui::title(palette).child("Language"),
        Some(detail.into_any_element()),
    )
    .child(ui::pop_up(
        palette,
        language_pop_up(dictation, view, focus, option_focus),
        toggle,
    ))
}

fn language_pop_up<'a>(
    dictation: &Entity<Dictation>,
    view: &Snapshot,
    focus: &'a FocusHandle,
    option_focus: &[FocusHandle],
) -> ui::PopUp<'a> {
    ui::PopUp {
        id: hook::id("home", "language"),
        label: "Language",
        current: language::label(&view.language).to_owned(),
        enabled: !view.picker_off,
        focus,
        menu: view
            .picker_open
            .then(|| menu(dictation, view, option_focus)),
    }
}

fn menu(dictation: &Entity<Dictation>, view: &Snapshot, focus: &[FocusHandle]) -> ui::Menu {
    let close = dictation.clone();
    let menu = ui::Menu::new(hook::id("home", "language.list"), move |cx| {
        close.update(cx, |me, cx| me.close_picker(cx))
    });
    view.codes
        .iter()
        .zip(focus)
        .fold(menu, |menu, (&code, focus)| {
            let dictation = dictation.clone();
            menu.option(
                hook::id("home", &format!("language.option.{code}")),
                language::label(code),
                None,
                code == view.language,
                focus,
                move |_, cx| {
                    dictation.update(cx, |me, cx| {
                        let _ = me.set_language(code, cx);
                    });
                },
            )
        })
}
