//! Talk back: the text with its player at the left, and the voice with its settings at the right.
//! Each side scrolls by itself.

use super::panel::{model_pop_up, notice_rows, own_voices_row, speed_row, unavailable_row};
use super::{ReadAloud, Recent, SKIP_MS, reader};
use crate::assets::pill;
use crate::history::playback::clock;
use crate::hook;
use crate::models::ModelState;
use crate::models::panel::format_size;
use crate::settings::{self, Settings, SettingsPage};
use crate::shell::Shell;
use crate::shortcuts::Shortcuts;
use crate::theme::{
    self, BODY, Palette, READER, SECONDARY, StyledType as _, TITLE, TOOLBAR_TITLE, radius, size,
    space,
};
use crate::tts_host::VoiceModel;
use crate::ui::{self, Kind};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div,
    px, relative, svg,
};
use hushpen_core::kokoro::VOICES;
use hushpen_core::kokoro::search::by_grade;
use hushpen_core::phonon;
use hushpen_core::shortcut::Slot;
use std::rc::Rc;

const SCOPE: &str = "read";
/// The voice card, and the narrower one of a small window.
const SIDE: f32 = 304.0;
const SIDE_SMALL: f32 = 288.0;
/// Under these widths of the page the card gets narrower, and the hint in the title bar goes.
const ROOM_FOR_SIDE: f32 = 760.0;
const ROOM_FOR_HINT: f32 = 800.0;
/// Under this width of the text the time line stands over the buttons of the player.
const ROOM_FOR_ONE_LINE: f32 = 480.0;
/// How many voices show before "Show all".
const FIRST_VOICES: usize = 6;
const VOICE_ROW: f32 = 44.0;
const LISTEN: f32 = 28.0;
const PLAY: f32 = 38.0;
const SKIP_ICON: f32 = 22.0;
/// An earlier text in "Go on where you stopped": its row, its play button, and its line.
const RECENT_ROW: f32 = 52.0;
const RECENT_PLAY: f32 = 28.0;
const RECENT_LINE: f32 = 90.0;
const RECENT_LINE_SMALL: f32 = 56.0;
/// The height of the window under everything but the earlier texts, so a low window lists fewer.
const OVER_RECENTS: f32 = 440.0;
/// The room of a time such as `12:34`, so the time line does not move with the numbers, and of the
/// wave of the wait in place of the first one.
const TIME: f32 = 42.0;

fn id(name: &str) -> SharedString {
    hook::id(SCOPE, name)
}

/// A press that changes the read. What goes wrong shows in the error line.
fn act<T>(
    read: &Entity<ReadAloud>,
    change: impl Fn(&mut ReadAloud, &mut gpui_kit::Context<ReadAloud>) -> T + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let (read, change) = (read.clone(), Rc::new(change));
    move |_, cx| {
        let (read, change) = (read.clone(), Rc::clone(&change));
        // The press runs inside the window's own update, which the text area needs to take a
        // pasted or an earlier text.
        cx.defer(move |cx| {
            read.update(cx, |read, cx| change(read, cx));
        });
    }
}

/// How wide the voice card is.
pub fn side_width(window: &Window) -> f32 {
    if f32::from(crate::window_chrome::page_width(window)) < ROOM_FOR_SIDE {
        SIDE_SMALL
    } else {
        SIDE
    }
}

fn has_text(read: &ReadAloud, cx: &App) -> bool {
    !read.text.read(cx).value().trim().is_empty()
}

/// The controls at the right of the title: the keys that read a selection, Open a File, and Paste
/// and Play. An empty page shows them in its middle instead.
pub fn toolbar(
    read: &Entity<ReadAloud>,
    shortcuts: Option<&Entity<Shortcuts>>,
    shell: &Entity<Shell>,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let me = read.read(cx);
    if me.needs_model() || !has_text(me, cx) {
        return Vec::new();
    }
    let palette = theme::palette(cx);
    let room = f32::from(crate::window_chrome::page_width(window)) >= ROOM_FOR_HINT;
    let hint = shortcuts
        .filter(|_| room)
        .map(|keys| key_hint(palette, me, keys, shell, cx));
    hint.into_iter()
        .chain([
            open_button(palette, read, me),
            paste_button(palette, read, me),
        ])
        .collect()
}

/// `Select text anywhere, press Ctrl+Cmd+S`, or where to set the keys while there are none.
fn key_hint(
    palette: Palette,
    me: &ReadAloud,
    shortcuts: &Entity<Shortcuts>,
    shell: &Entity<Shell>,
    cx: &App,
) -> AnyElement {
    let keys = shortcuts.read(cx);
    let text = if keys.is_live(Slot::ReadAloud) {
        format!(
            "Select text anywhere, press {}",
            keys.display(Slot::ReadAloud)
        )
    } else {
        "Set a key to read selected text".to_owned()
    };
    let shell = shell.clone();
    div()
        .id(id("hint"))
        .test_support()
        .role(Role::Button)
        .aria_label(text.clone())
        .track_focus(&me.focus.hint)
        .flex()
        .items_center()
        .h(px(size::BUTTON_HEIGHT))
        .px(px(space::SM))
        .rounded(px(radius::BUTTON))
        .cursor_pointer()
        .focus_visible(move |style| style.bg(palette.focus()))
        .text_token(SECONDARY)
        .text_color(palette.label_tertiary)
        .hover(move |style| style.text_color(palette.label_secondary))
        .on_click(move |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(SettingsPage::ReadAloud, cx)
            })
        })
        .child(text)
        .into_any_element()
}

fn open_button(palette: Palette, read: &Entity<ReadAloud>, me: &ReadAloud) -> AnyElement {
    ui::wide_button(
        palette,
        id("open"),
        "Open a File",
        IconName::FolderOpen,
        0.0,
        Kind::Plain,
        Some(&me.focus.open),
        !me.choosing(),
        act(read, ReadAloud::choose_text_file),
    )
    .into_any_element()
}

fn paste_button(palette: Palette, read: &Entity<ReadAloud>, me: &ReadAloud) -> AnyElement {
    ui::wide_button(
        palette,
        id("paste"),
        "Paste and Play",
        IconName::ClipboardPaste,
        0.0,
        Kind::Default,
        Some(&me.focus.paste),
        me.unavailable().is_none(),
        act(read, ReadAloud::paste_and_play),
    )
    .into_any_element()
}

pub fn render(
    read: &Entity<ReadAloud>,
    settings: Option<&Entity<Settings>>,
    shortcuts: Option<&Entity<Shortcuts>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let side = side_width(window);
    let text_width = f32::from(crate::window_chrome::page_width(window)) - size::CARD_GAP - side;
    div()
        .id(id("view"))
        .test_support()
        .flex()
        .gap(px(size::CARD_GAP))
        .size_full()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(text_card(read, shortcuts, text_width, window, cx)),
        )
        .child(
            div()
                .flex_none()
                .w(px(side))
                .h_full()
                .child(voice_card(read, settings, shortcuts, side, window, cx)),
        )
        .into_any_element()
}

/// The text, what went wrong, and the player.
fn text_card(
    read: &Entity<ReadAloud>,
    shortcuts: Option<&Entity<Shortcuts>>,
    width: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = theme::palette(cx);
    let notices = notice_rows(palette, read, SCOPE, cx);
    let text = if read.read(cx).shows_read() {
        reader::render(read, window, cx)
    } else {
        let room = f32::from(window.viewport_size().height) - OVER_RECENTS;
        text_field(
            palette,
            read,
            shortcuts,
            if width < ROOM_FOR_ONE_LINE {
                RECENT_LINE_SMALL
            } else {
                RECENT_LINE
            },
            (room / RECENT_ROW).max(0.0) as usize,
            cx,
        )
    };
    let mut card = ui::group_frame(id("text.card"), palette)
        .h_full()
        .child(div().relative().flex_1().min_h_0().w_full().child(text));
    for notice in notices {
        card = card.child(ui::line(palette)).child(notice);
    }
    card.child(
        div()
            .flex_none()
            .w_full()
            .h(theme::hairline())
            .bg(palette.line),
    )
    .child(player(palette, read, width, cx))
    .into_any_element()
}

/// The field of the text. While it is empty, the ways to fill it stand in its middle with up to
/// `most` earlier texts under them, and a click beside them still puts the caret in the field.
fn text_field(
    palette: Palette,
    read: &Entity<ReadAloud>,
    shortcuts: Option<&Entity<Shortcuts>>,
    bar: f32,
    most: usize,
    cx: &App,
) -> AnyElement {
    let me = read.read(cx);
    let empty = (!has_text(me, cx)).then(|| {
        let keys = shortcuts
            .map(|keys| keys.read(cx))
            .filter(|keys| keys.is_live(Slot::ReadAloud))
            .map(|keys| {
                format!(
                    "In any app: select text and press {}.",
                    keys.display(Slot::ReadAloud)
                )
            });
        let line = |text: String| {
            div()
                .text_token(BODY)
                .text_color(palette.label_secondary)
                .text_center()
                .child(text)
        };
        let ways = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(space::MD))
            .px(px(size::ROW_PADDING))
            .child(
                div()
                    .id(id("empty"))
                    .test_support()
                    .aria_label("What should I read?")
                    .text_token(TITLE)
                    .text_center()
                    .child("What should I read?"),
            )
            .child(line(
                "Copy something, then one click. Or type here, or drop a file.".to_owned(),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(space::SM))
                    .py(px(space::SM))
                    .child(paste_button(palette, read, me))
                    .child(open_button(palette, read, me)),
            )
            .children(keys.map(line));
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .child(ways)
            .children(recents(palette, read, me, bar, most))
    });
    div()
        .id(id("text"))
        .test_support()
        .relative()
        .size_full()
        .py(px(space::SM))
        // The text area adds 10 px at both sides and 10 px more at the right, so the words stay
        // where the read draws them.
        .pl(px(space::SM + space::XXS))
        .child(
            Textarea::new(&me.text)
                .aria_label("Text to read aloud")
                .appearance(false)
                .bordered(false)
                .h(relative(1.0))
                .text_token(READER),
        )
        .children(empty)
        .into_any_element()
}

/// "Go on where you stopped": the texts that were read last.
fn recents(
    palette: Palette,
    read: &Entity<ReadAloud>,
    me: &ReadAloud,
    bar: f32,
    most: usize,
) -> Option<AnyElement> {
    let shown: Vec<_> = me.recents().iter().take(most).collect();
    if shown.is_empty() || me.needs_model() {
        return None;
    }
    let mut list = div()
        .id(id("recents"))
        .test_support()
        .occlude()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .pb(px(space::SM))
        .child(div().pb(px(space::SM)).child(ui::heading(
            palette,
            id("recents.heading"),
            "Go on where you stopped",
        )));
    for (at, recent) in shown.into_iter().enumerate() {
        list = list
            .child(ui::line(palette))
            .child(recent_row(palette, read, me, bar, at, recent));
    }
    Some(list.into_any_element())
}

fn recent_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    me: &ReadAloud,
    bar: f32,
    at: usize,
    recent: &Recent,
) -> AnyElement {
    let [play_focus, save_focus] = &me.focus.recents[at];
    let (row, play) = (
        hook::indexed(SCOPE, "recent.row", at),
        hook::indexed(SCOPE, "recent.play", at),
    );
    let go_on = || {
        let id = recent.id.clone();
        act(read, move |read, cx| read.go_on_with(&id, cx))
    };
    let (press, press_row) = (go_on(), go_on());
    let pressed = theme::faded(palette.accent, 0.7);
    let button = div()
        .id(play.clone())
        .test_support()
        .role(Role::Button)
        .aria_label(format!("Play {}", recent.title))
        .relative()
        .track_focus(play_focus)
        .focus_visible(move |style| style.bg(pressed))
        .active(move |style| style.bg(pressed))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(RECENT_PLAY))
        .rounded(px(radius::FULL))
        .bg(palette.accent)
        .child(ui::hover_fill(&play, palette.hover_accent, radius::FULL))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            press(window, cx)
        })
        .child(
            svg()
                .path(pill::PLAY)
                .size(px(size::QUIET_ICON))
                .text_color(palette.on_accent),
        );
    // The place of a button that is not there stays, so the lines end at one edge.
    let save = div()
        .flex_none()
        .size(px(size::BUTTON_HEIGHT))
        .children(recent.has_audio.then(|| {
            let id = recent.id.clone();
            ui::icon_button_enabled(
                palette,
                hook::indexed(SCOPE, "recent.save", at),
                IconName::Download,
                format!("Save the audio of {}", recent.title),
                "Save Audio",
                save_focus,
                !me.choosing(),
                act(read, move |read, cx| read.save_recent(&id, cx)),
            )
        }));
    div()
        .id(row)
        .test_support()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .w_full()
        .h(px(RECENT_ROW))
        .flex_none()
        .px(px(size::ROW_PADDING))
        .cursor_pointer()
        .on_click(move |_, window, cx| press_row(window, cx))
        .child(button)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(ui::title(palette).child(recent.title.clone()))
                .child(
                    ui::secondary(palette)
                        .truncate()
                        .child(recent.detail.clone()),
                ),
        )
        .child(
            div()
                .id(hook::indexed(SCOPE, "recent.heard", at))
                .test_support()
                .flex_none()
                .w(px(bar))
                .child(ui::track_in(palette, recent.heard, palette.accent_mark)),
        )
        .child(save)
        .into_any_element()
}

/// Back, play, forward, the time line, and Save Audio.
fn player(palette: Palette, read: &Entity<ReadAloud>, width: f32, cx: &App) -> AnyElement {
    let me = read.read(cx);
    let time = me.timeline();
    let (reading, soon) = (me.reading(), me.reading_soon());
    let can_speak = me.unavailable().is_none() && has_text(me, cx);
    let can_move = time.made > 0;
    let one_line = width >= ROOM_FOR_ONE_LINE;
    let clock_of = |name: &str, ms: u64| {
        let text = clock(ms);
        ui::value(palette)
            .id(id(name))
            .test_support()
            .aria_label(text.clone())
            .flex_none()
            .min_w(px(TIME))
            .child(text)
    };
    let total = time.total.max(1);
    let elapsed = if soon {
        div()
            .flex_none()
            .w(px(TIME))
            .child(ui::waiting(palette, id("starting")))
            .into_any_element()
    } else {
        // Both times stand close to the line between them.
        clock_of("time", time.position)
            .text_right()
            .into_any_element()
    };
    let way = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .flex_1()
        .min_w_0()
        .child(elapsed)
        .child(ui::wide_slider(
            palette,
            ui::Slider {
                id: id("seek"),
                label: "Time",
                position: time.position as f32 / total as f32,
                reading: format!("{} of {}", clock(time.position), clock(time.total)),
                focus: &me.focus.time,
            },
            {
                let read = read.clone();
                move |at: f32, cx: &mut App| {
                    let ms = (f64::from(at) * total as f64) as u64;
                    read.update(cx, |read, cx| read.seek(ms, cx))
                }
            },
        ))
        .child(clock_of("total", time.total));
    let buttons = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::SM))
        .child(skip(palette, read, false, &me.focus.back, can_move))
        .child(play(palette, read, reading, &me.focus.play, can_speak))
        .child(skip(palette, read, true, &me.focus.forward, can_move));
    let edit = me.shows_read().then(|| {
        ui::icon_button(
            palette,
            id("edit"),
            IconName::Pencil,
            "Edit Text".to_owned(),
            "Edit Text",
            &me.focus.edit,
            act(read, ReadAloud::edit),
        )
    });
    let saving = me.exporting();
    let save = ui::wide_button(
        palette,
        id("export"),
        if saving {
            "Saving\u{2026}"
        } else {
            "Save Audio"
        },
        IconName::Download,
        0.0,
        Kind::Plain,
        Some(&me.focus.export),
        can_speak && !saving && !me.choosing(),
        act(read, ReadAloud::export),
    );
    let end = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::SM))
        .children(edit)
        .child(save);
    let bar = div()
        .id(id("player"))
        .test_support()
        .flex()
        .flex_none()
        .w_full()
        .px(px(size::ROW_PADDING));
    if one_line {
        bar.items_center()
            .gap(px(space::MD))
            .h(px(66.0))
            .child(buttons)
            .child(way)
            .child(end)
    } else {
        bar.flex_col()
            .gap(px(space::SM))
            .py(px(space::MD))
            .child(way.flex_none().w_full())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(buttons)
                    .child(end),
            )
    }
    .into_any_element()
}

/// The round button that plays and pauses.
fn play(
    palette: Palette,
    read: &Entity<ReadAloud>,
    reading: bool,
    focus: &FocusHandle,
    enabled: bool,
) -> impl IntoElement {
    let button = id("play");
    let (fill, tone) = if enabled {
        (palette.accent, palette.on_accent)
    } else {
        (palette.control, palette.label_tertiary)
    };
    hook::mark_disabled(&button, !enabled);
    let icon = ui::swap_icon(
        &button,
        [pill::PLAY, pill::PAUSE].map(SharedString::from),
        [tone; 2],
        18.0,
        reading,
    );
    let pressed = theme::faded(palette.accent, 0.7);
    let element = div()
        .id(button.clone())
        .relative()
        .test_support()
        .role(Role::Button)
        .aria_label(if reading { "Pause" } else { "Play" })
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(PLAY))
        .rounded(px(radius::FULL))
        .bg(fill)
        .track_focus(focus)
        .focus_visible(move |style| style.bg(pressed));
    let element = if enabled {
        let press = act(read, ReadAloud::toggle);
        element
            .child(ui::hover_fill(&button, palette.hover_accent, radius::FULL))
            .cursor_pointer()
            .active(move |style| style.bg(pressed))
            .on_click(move |_, window, cx| press(window, cx))
    } else {
        element
    };
    ui::announced(element.child(icon), !enabled)
}

/// Ten seconds back, or on with `forward`.
fn skip(
    palette: Palette,
    read: &Entity<ReadAloud>,
    forward: bool,
    focus: &FocusHandle,
    enabled: bool,
) -> impl IntoElement {
    let (name, label, icon, by) = if forward {
        ("forward", "Forward 10 Seconds", IconName::RotateCw, SKIP_MS)
    } else {
        ("back", "Back 10 Seconds", IconName::RotateCcw, -SKIP_MS)
    };
    let button = id(name);
    hook::mark_disabled(&button, !enabled);
    let tone = if enabled {
        palette.label
    } else {
        palette.label_tertiary
    };
    let element = div()
        .id(button.clone())
        .relative()
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(PLAY - space::XS))
        .rounded(px(radius::FULL))
        .track_focus(focus)
        .focus_visible(move |style| style.bg(palette.focus()));
    let element = ui::tooltip(element, label);
    let element = if enabled {
        let press = act(read, move |read, cx| read.skip(by, cx));
        element
            .child(ui::hover_fill(&button, palette.selection, radius::FULL))
            .cursor_pointer()
            .active(move |style| style.bg(palette.control))
            .on_click(move |_, window, cx| press(window, cx))
    } else {
        element
    };
    let element = element
        .child(
            svg()
                .path(icon.path())
                .size(px(SKIP_ICON))
                .flex_none()
                .text_color(tone),
        )
        .child(
            // The number belongs to the icon; the name of the button says it in words.
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .pt(px(1.0))
                .text_size(px(8.0))
                .font_weight(FontWeight::BOLD)
                .text_color(tone)
                .child("10"),
        );
    ui::announced(element, !enabled)
}

/// The voice and everything its model can do. While the model is not on this computer, the models
/// with their downloads stand here.
fn voice_card(
    read: &Entity<ReadAloud>,
    settings: Option<&Entity<Settings>>,
    shortcuts: Option<&Entity<Shortcuts>>,
    width: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = theme::palette(cx);
    let scroll = ui::scroll_handle(id("voice.place"), window, cx);
    let body = if read.read(cx).needs_model() && read.read(cx).models.is_some() {
        get_a_voice(palette, read, cx)
    } else {
        ui::short_sliders(|| voices(palette, read, settings, shortcuts, width, cx))
    };
    ui::group_frame(id("voice.card"), palette)
        .h_full()
        .child(
            div()
                .id(id("voice.scroll"))
                .test_support()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .children(body)
                .child(ui::card_fade(&scroll, palette.group)),
        )
        .into_any_element()
}

fn head(palette: Palette, title: &'static str, end: Option<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(space::MD))
        .w_full()
        .h(px(size::CARD_GAP + size::BUTTON_HEIGHT + space::SM))
        .pt(px(space::SM))
        .px(px(size::ROW_PADDING))
        .child(
            div()
                .id(id("voice.heading"))
                .test_support()
                .role(Role::Heading)
                .aria_label(title)
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .child(title),
        )
        .children(end)
        .into_any_element()
}

/// A voice as a row shows it.
struct Line {
    id: String,
    name: String,
    group: String,
    chosen: bool,
}

fn lines(me: &ReadAloud) -> Vec<Line> {
    let line = |chosen: &str, id: &str, name: String, group: &str| Line {
        chosen: id == chosen,
        id: id.to_owned(),
        name,
        group: group.to_owned(),
    };
    match me.model() {
        VoiceModel::Kokoro => {
            let (chosen, mixed) = (me.voice().id, me.blend().len());
            let mut voices = by_grade(VOICES.iter());
            // The best voice of each group leads, so the short list has women and men, American
            // and British.
            let mut seen = Vec::new();
            voices.sort_by_cached_key(|voice| {
                let again = seen.contains(&voice.group());
                seen.push(voice.group());
                again
            });
            voices
                .into_iter()
                .map(|voice| {
                    let mut line = line(chosen, voice.id, voice.name(), voice.group());
                    if line.chosen && mixed > 0 {
                        line.group = format!("Mix of {} voices", mixed + 1);
                    }
                    line
                })
                .collect()
        }
        VoiceModel::Phonon => {
            let chosen = me.phonon_voice().id;
            let voices = phonon::VOICES.iter();
            voices
                .map(|voice| line(chosen, voice.id, voice.name.to_owned(), voice.group))
                .collect()
        }
        VoiceModel::NeuTts => {
            let chosen = me.neutts_voice().id;
            let voices = me.neutts_voices().into_iter();
            voices
                .map(|voice| line(&chosen, &voice.id, voice.name, &voice.group))
                .collect()
        }
    }
}

/// What another voice model can do and `model` cannot, in one line.
fn elsewhere(model: VoiceModel) -> String {
    [
        (VoiceModel::Kokoro, "mix voices"),
        (VoiceModel::NeuTts, "make a voice from a recording"),
    ]
    .into_iter()
    .filter(|(other, _)| *other != model)
    .map(|(other, what)| format!("{} can {what}.", other.name()))
    .collect::<Vec<_>>()
    .join(" ")
}

fn voices(
    palette: Palette,
    read: &Entity<ReadAloud>,
    settings: Option<&Entity<Settings>>,
    shortcuts: Option<&Entity<Shortcuts>>,
    width: f32,
    cx: &mut App,
) -> Vec<AnyElement> {
    let all = lines(read.read(cx));
    let count = all.len();
    read.update(cx, |read, cx| read.voice_stops(count, cx));
    let me = read.read(cx);
    let pop_up = ui::same_width(Some(width / 2.0), || model_pop_up(palette, read, SCOPE, cx));
    let mut body = vec![head(palette, "Voice", Some(pop_up))];
    body.extend(unavailable_row(palette, read, SCOPE, cx));
    let open = me.all_voices() || count <= FIRST_VOICES + 1;
    let rows = all
        .iter()
        .enumerate()
        .filter(|(at, line)| open || *at < FIRST_VOICES || line.chosen)
        .map(|(at, line)| voice_row(palette, read, me, at, line));
    body.push(
        div()
            .id(id("voices"))
            .test_support()
            .role(Role::RadioGroup)
            .aria_label("Voice")
            .flex()
            .flex_col()
            .flex_none()
            .px(px(size::ROW_PADDING - space::SM))
            .children(rows)
            .into_any_element(),
    );
    if count > FIRST_VOICES + 1 {
        let label = if open {
            "Show fewer".to_owned()
        } else {
            format!("Show all {count} voices")
        };
        body.push(show_all(palette, read, me, label));
    }
    body.push(ui::line(palette).mt(px(space::SM)).into_any_element());
    body.push(speed_row(palette, read, SCOPE, cx));
    if me.model() == VoiceModel::NeuTts {
        body.push(ui::line(palette).into_any_element());
        body.push(own_voices_row(palette, read, SCOPE, me));
    }
    let can = elsewhere(me.model());
    body.push(ui::line(palette).into_any_element());
    body.push(
        div()
            .id(id("elsewhere"))
            .test_support()
            .aria_label(can.clone())
            .flex_none()
            .px(px(size::ROW_PADDING))
            .py(px(space::MD))
            .text_token(SECONDARY)
            .text_color(palette.label_secondary)
            .child(can)
            .into_any_element(),
    );
    let (advanced, focus) = (me.advanced_open(), me.focus.advanced.clone());
    if let Some(settings) = settings {
        let rows = settings::reading(settings, shortcuts, width - 2.0 * size::ROW_PADDING, cx);
        let toggle = read.clone();
        body.push(ui::line(palette).into_any_element());
        body.push(ui::fold(
            palette,
            id("advanced"),
            "Advanced",
            advanced,
            &focus,
            rows,
            move |cx| toggle.update(cx, |read, cx| read.toggle_advanced(cx)),
        ));
    }
    body
}

/// A voice: a button that plays a sample of it, its name and what it is, and a check on the one
/// that reads. A press on the row chooses it.
fn voice_row(
    palette: Palette,
    read: &Entity<ReadAloud>,
    me: &ReadAloud,
    at: usize,
    line: &Line,
) -> AnyElement {
    let Some([listen_focus, row_focus]) = me.focus.voices.get(at) else {
        return div().into_any_element();
    };
    let palette = palette.in_row(line.chosen);
    let sounding = me.previewed_voice() == Some(line.id.as_str());
    let (row, listen) = (
        hook::indexed(SCOPE, "voice.row", at),
        hook::indexed(SCOPE, "voice.listen", at),
    );
    let name = SharedString::from(line.name.clone());
    let sample = {
        let voice = line.id.clone();
        act(read, move |read, cx| read.preview_voice(&voice, cx))
    };
    let choose = {
        let voice = line.id.clone();
        act(read, move |read, cx| read.set_voice(&voice, cx))
    };
    let icon = if sounding && me.starting() {
        ui::waiting(palette, hook::indexed(SCOPE, "voice.starting", at)).into_any_element()
    } else {
        ui::swap_icon(
            &listen,
            [IconName::Play, IconName::Square].map(|icon| icon.path()),
            [palette.label; 2],
            size::QUIET_ICON,
            sounding,
        )
        .into_any_element()
    };
    let fill = if line.chosen {
        div().bg(palette.control)
    } else {
        div()
    };
    div()
        .id(row.clone())
        .test_support()
        .role(Role::RadioButton)
        .aria_label(format!("{}, {}", line.name, line.group))
        .aria_toggled(if line.chosen {
            Toggled::True
        } else {
            Toggled::False
        })
        .relative()
        .track_focus(row_focus)
        .focus_visible(move |style| style.bg(palette.focus()))
        .flex()
        .items_center()
        .gap(px(space::MD - space::XXS))
        .w_full()
        .h(px(VOICE_ROW))
        .flex_none()
        .px(px(space::SM))
        .rounded(px(radius::SELECTION))
        .cursor_pointer()
        .child(fill.absolute().inset_0().rounded(px(radius::SELECTION)))
        .child(ui::hover_fill(&row, palette.hover(), radius::SELECTION))
        .on_click(move |_, window, cx| choose(window, cx))
        .child(
            div()
                .id(listen.clone())
                .test_support()
                .role(Role::Button)
                .aria_label(if sounding {
                    format!("Stop {name}")
                } else {
                    format!("Listen to {name}")
                })
                .relative()
                .track_focus(listen_focus)
                .focus_visible(move |style| style.bg(palette.focus()))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(LISTEN))
                .rounded(px(radius::BUTTON))
                .bg(palette.control)
                .child(ui::hover_fill(&listen, palette.hover(), radius::BUTTON))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    sample(window, cx)
                })
                .child(icon),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(ui::title(palette).truncate().child(name.clone()))
                .child(ui::secondary(palette).truncate().child(line.group.clone())),
        )
        .children(line.chosen.then(|| {
            svg()
                .path(IconName::Check.path())
                .size(px(size::QUIET_ICON))
                .flex_none()
                .text_color(palette.accent_text)
        }))
        .into_any_element()
}

fn show_all(
    palette: Palette,
    read: &Entity<ReadAloud>,
    me: &ReadAloud,
    label: String,
) -> AnyElement {
    let toggle = act(read, ReadAloud::toggle_all_voices);
    div()
        .id(id("voices.more"))
        .test_support()
        .role(Role::Button)
        .aria_label(label.clone())
        .track_focus(&me.focus.more)
        .focus_visible(move |style| style.bg(palette.focus()))
        .flex()
        .flex_none()
        .items_center()
        .h(px(size::BUTTON_HEIGHT + space::XS))
        .mx(px(size::ROW_PADDING - space::SM))
        .px(px(space::SM))
        .rounded(px(radius::SELECTION))
        .cursor_pointer()
        .text_token(SECONDARY)
        .text_color(palette.label_secondary)
        .hover(move |style| style.text_color(palette.label))
        .on_click(move |_, window, cx| toggle(window, cx))
        .child(label)
        .into_any_element()
}

/// The voice models with a download each. One download is enough to start.
fn get_a_voice(palette: Palette, read: &Entity<ReadAloud>, cx: &App) -> Vec<AnyElement> {
    let me = read.read(cx);
    let models = me.models.as_ref().map(|models| models.read(cx));
    let mut body = vec![
        head(palette, "First, get a voice", None),
        div()
            .flex_none()
            .px(px(size::ROW_PADDING))
            .pb(px(space::SM))
            .text_token(BODY)
            .text_color(palette.label_secondary)
            .child("One download, then press Play.")
            .into_any_element(),
    ];
    for (model, focus) in VoiceModel::ALL.into_iter().zip(&me.focus.downloads) {
        let Some(row) = models.and_then(|models| models.row(model.id())) else {
            continue;
        };
        let detail = match row.state {
            ModelState::Downloading { done, total } => {
                format!("Downloading {}%", done * 100 / total.max(1))
            }
            ModelState::Verifying => "Checking the download\u{2026}".to_owned(),
            ModelState::Failed => "The download failed. Try again.".to_owned(),
            ModelState::Ready => "On this computer".to_owned(),
            ModelState::NotDownloaded => {
                let about = match model {
                    VoiceModel::Kokoro => "28 English voices",
                    VoiceModel::Phonon => "30 English voices",
                    VoiceModel::NeuTts => "9 languages",
                };
                format!("{about}, {}", format_size(row.entry.bytes()))
            }
        };
        let ready = row.state == ModelState::Ready;
        let idle = matches!(
            row.state,
            ModelState::NotDownloaded | ModelState::Failed | ModelState::Ready
        );
        body.push(ui::line(palette).into_any_element());
        body.push(ui::labeled_row(
            palette,
            id(&format!("get.{}.row", model.key())),
            model.name(),
            Some(detail),
            ui::button(
                palette,
                id(&format!("get.{}", model.key())),
                if ready { "Use" } else { "Download" },
                if model == VoiceModel::Kokoro && idle {
                    Kind::Default
                } else {
                    Kind::Plain
                },
                Some(focus),
                idle,
                act(read, move |read, cx| read.get(model, cx)),
            ),
        ));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_says_which_model_can_do_more() {
        assert_eq!(
            elsewhere(VoiceModel::Kokoro),
            "NeuTTS can make a voice from a recording."
        );
        assert_eq!(elsewhere(VoiceModel::NeuTts), "Kokoro can mix voices.");
        assert_eq!(
            elsewhere(VoiceModel::Phonon),
            "Kokoro can mix voices. NeuTTS can make a voice from a recording."
        );
    }

    #[test]
    fn the_numbers_of_voices_are_true() {
        assert_eq!(VOICES.len(), 28);
        assert_eq!(phonon::VOICES.len(), 30);
    }
}
