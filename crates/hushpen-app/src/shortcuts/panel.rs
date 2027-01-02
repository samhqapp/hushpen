//! The rows of the Shortcuts section of Settings: a row for each shortcut with, lightest to
//! heaviest, a reset button, its recorder field, and its switch; the reason a shortcut was
//! refused or does not run; how to free a shortcut that something else runs; and the button that
//! puts all of them back to their defaults.

use super::Shortcuts;
use crate::hook;
use crate::theme::{self, BUTTON, Palette, SECONDARY, StyledType, radius, size, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, Div, Entity, FocusHandle, InteractiveElement,
    IntoElement as _, ParentElement, Role, StatefulInteractiveElement, Styled, Window, div, point,
    px,
};
use hushpen_core::shortcut::Slot;

struct Row {
    slot: Slot,
    title: &'static str,
    detail: String,
    shown: String,
    recording: bool,
    /// The key listener runs, so the shortcut can be recorded.
    enabled: bool,
    /// The user has the shortcut on.
    on: bool,
    is_default: bool,
    error: Option<String>,
    /// How to free a shortcut that something else runs, and whether its settings can be opened.
    steps: Option<(String, bool)>,
    focus: FocusHandle,
    reset_focus: FocusHandle,
    switch_focus: FocusHandle,
}

/// The name of a shortcut, and the help where the name does not say it all. The recorder field
/// leaves it about 115 px on a page of two columns.
fn text_of(slot: Slot) -> (&'static str, &'static str) {
    match slot {
        Slot::Hold => ("Hold to dictate", ""),
        Slot::HandsFree => ("Dictate without holding a key", "Press again to stop"),
        Slot::PasteLast => ("Paste last transcript", ""),
        Slot::Command => ("Edit by voice", "Say what to change"),
        Slot::ReadAloud => ("Read aloud", ""),
        Slot::CleanSelection => ("Clean up selection", "Undo brings it back"),
    }
}

/// The word on the button that opens Permissions next to `message`: it names what the message asks
/// for, or the page that may help.
pub fn permissions_word(message: &str) -> &'static str {
    if message == hushpen_platform::keys::NEEDS_PERMISSION
        || message == crate::mic::NEEDS_PERMISSION
    {
        "Allow"
    } else {
        "Open Permissions"
    }
}

/// The notice that the shortcuts cannot work here, such as on Wayland, or nothing.
/// `button` opens the page that can fix it.
pub fn keys_off_row(
    shortcuts: &Entity<Shortcuts>,
    button: AnyElement,
    cx: &mut App,
) -> Option<AnyElement> {
    let palette = theme::palette(cx);
    let message = shortcuts.read(cx).why_off()?.to_owned();
    Some(ui::notice_row(
        palette,
        hook::id("settings", "shortcut.keys-off"),
        message,
        Notice::Info,
        Some(button),
    ))
}

/// How the rows look on the page that shows them.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// How wide the recorder field is.
    pub field: f32,
    /// Whether the help of a shortcut shows under its name.
    pub help: bool,
    /// The card has little room, as in two columns, so long keys take a second line.
    pub narrow: bool,
    /// The field stands under the name, in a card too narrow for both.
    pub stacked: bool,
}

/// The row of one shortcut with its recorder field, and the reason under it when the last
/// shortcut recorded for it was refused.
pub fn slot_rows(
    shortcuts: &Entity<Shortcuts>,
    slot: Slot,
    look: Look,
    cx: &mut App,
) -> Vec<AnyElement> {
    let palette = theme::palette(cx);
    let row = {
        let me = shortcuts.read(cx);
        let (title, detail) = text_of(slot);
        let recording = me.recording() == Some(slot);
        let shown = if recording {
            me.progress()
                .unwrap_or_else(|| "Press the shortcut".to_owned())
        } else {
            me.display(slot)
        };
        let index = Slot::ALL.iter().position(|each| *each == slot).unwrap_or(0);
        let built_in = me.value(Slot::HandsFree).combo().is_none();
        let detail = match slot {
            Slot::Hold if !me.is_on(slot) && me.is_on(Slot::HandsFree) && built_in => {
                "Pressing twice works".to_owned()
            }
            _ => detail.to_owned(),
        };
        Row {
            slot,
            title,
            detail,
            shown,
            recording,
            enabled: me.why_off().is_none(),
            on: me.is_on(slot),
            is_default: me.is_default(slot),
            error: me.failure(slot).map(|refusal| refusal.message.clone()),
            steps: me.failure(slot).and_then(|refusal| {
                let steps = refusal.steps.clone()?;
                Some((steps, refusal.open.is_some()))
            }),
            focus: me.field_focus[index].clone(),
            reset_focus: me.slot_reset_focus[index].clone(),
            switch_focus: me.switch_focus[index].clone(),
        }
    };
    let (error, steps) = (row.error.clone(), row.steps.clone());
    let mut rows = vec![shortcut_row(palette, shortcuts, row, look)];
    if let Some(message) = error {
        rows.push(ui::notice_row(
            palette,
            hook::id("settings", &format!("shortcut.{}.error", slot.key())),
            message,
            Notice::Alert,
            None,
        ));
    }
    if let Some((steps, can_open)) = steps {
        let open = can_open.then(|| {
            let shortcuts = shortcuts.clone();
            ui::button(
                palette,
                hook::id("settings", &format!("shortcut.{}.open", slot.key())),
                "Open Settings",
                Kind::Plain,
                None,
                true,
                move |_: &mut Window, cx: &mut App| {
                    if let Err(error) = shortcuts.read(cx).open_conflict_settings(slot) {
                        log::warn!("{error}");
                    }
                },
            )
            .into_any_element()
        });
        rows.push(ui::notice_row(
            palette,
            hook::id("settings", &format!("shortcut.{}.steps", slot.key())),
            steps,
            Notice::Info,
            open,
        ));
    }
    rows
}

/// The button that puts every shortcut back to its default and turns it on.
pub fn reset_button(shortcuts: &Entity<Shortcuts>, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let reset_focus = shortcuts.read(cx).reset_focus.clone();
    let reset = {
        let shortcuts = shortcuts.clone();
        move |_: &mut Window, cx: &mut App| {
            shortcuts.update(cx, |shortcuts, cx| {
                if let Err(error) = shortcuts.reset_all(cx) {
                    log::warn!("the shortcuts could not be reset: {error}");
                }
            });
        }
    };
    ui::button(
        palette,
        hook::id("settings", "shortcut.reset"),
        "Reset to default",
        Kind::Plain,
        Some(&reset_focus),
        true,
        reset,
    )
    .into_any_element()
}

/// A part of a shortcut as it is shown: a key, or a small word between keys.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Key(String),
    Word(String),
}

/// The keys of each shortcut in `shown`, such as "Right \u{2325} ×2 or Right \u{2325}+Space".
fn parts_of(shown: &str) -> Vec<Vec<Part>> {
    let one = |shortcut: &str| {
        let (keys, twice) = match shortcut.strip_suffix(" ×2") {
            Some(keys) => (keys, true),
            None => (shortcut, false),
        };
        // A plus at the end, and the one of the keypad, is the key itself and not a join.
        const PLUS: &str = "\u{1}";
        let keypad = format!("Keypad {PLUS}");
        let mut keys = keys.replace("Keypad +", &keypad);
        if keys.ends_with('+') {
            keys.pop();
            keys.push_str(PLUS);
        }
        let mut parts = Vec::new();
        for key in keys.split('+') {
            // The Mac writes its signs with nothing between them, such as ⌃⌘V.
            let mut rest = key;
            while let Some(sign) = rest.chars().next().filter(|sign| "⌃⌥⇧⌘".contains(*sign))
            {
                parts.push(Part::Key(sign.to_string()));
                rest = &rest[sign.len_utf8()..];
            }
            if !rest.is_empty() {
                parts.push(Part::Key(rest.replace(PLUS, "+")));
            }
        }
        if twice {
            parts.push(Part::Word("twice".to_owned()));
        }
        parts
    };
    shown.split(" or ").map(one).collect()
}

/// The face of a key: a fill with a darker lip under it.
fn key_shape<T: Styled>(face: T, palette: Palette, on: bool) -> T {
    let strength = if on { 1.0 } else { 0.25 };
    face.rounded(px(radius::BUTTON))
        .bg(theme::faded(palette.key_face, strength))
        .shadow(vec![BoxShadow {
            color: theme::faded(palette.key_lip, strength).into(),
            offset: point(px(0.0), px(-2.0)),
            blur_radius: px(0.0),
            spread_radius: px(0.0),
            inset: true,
        }])
}

/// The keys of a shortcut, each in a shape of its own. Two shortcuts stand on two lines.
fn key_caps(shown: &str, palette: Palette, on: bool) -> Div {
    let tone = if on {
        palette.label
    } else {
        palette.label_secondary
    };
    let quiet = palette.label_secondary;
    let word = |text: String| {
        div()
            .text_token(SECONDARY)
            .text_color(quiet)
            .child(text)
            .into_any_element()
    };
    let lines = parts_of(shown)
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let parts = line.into_iter().map(|part| match part {
                Part::Word(text) => word(text),
                Part::Key(text) => {
                    let face = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .h(px(22.0))
                        .min_w(px(22.0))
                        .px(px(space::SM - 2.0))
                        .pb(px(2.0))
                        .text_color(tone)
                        .child(text);
                    key_shape(face, palette, on).into_any_element()
                }
            });
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(space::XS))
                .children((index > 0).then(|| word("or".to_owned())))
                .children(parts)
        });
    div()
        .flex()
        .flex_col()
        .gap(px(space::XXS))
        .py(px(space::XXS))
        .children(lines)
}

fn shortcut_row(
    palette: Palette,
    shortcuts: &Entity<Shortcuts>,
    row: Row,
    look: Look,
) -> AnyElement {
    let key = row.slot.key();
    let toggle = {
        let shortcuts = shortcuts.clone();
        let slot = row.slot;
        move |cx: &mut App| {
            shortcuts.update(cx, |shortcuts, cx| {
                if shortcuts.recording() == Some(slot) {
                    shortcuts.cancel_recording(cx);
                } else if let Err(error) = shortcuts.start_recording(slot, cx) {
                    log::debug!("the recorder did not open: {error}");
                }
            });
        }
    };
    let usable = row.enabled && row.on;
    // Dark shows each key in a shape of its own. Light shows the shortcut as words.
    let keys = palette.appearance.is_dark();
    let caps = keys && !row.recording;
    let field_id = hook::id("settings", &format!("shortcut.{key}"));
    let hover = usable.then(|| ui::hover_fill(&field_id, palette.hover(), radius::BUTTON));
    let mut field = div()
        .id(field_id)
        .relative()
        .children(hover)
        .test_support()
        .role(Role::Button)
        .aria_label(row.shown.clone())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .w(px(look.field))
        .min_h(px(size::BUTTON_HEIGHT))
        .py(px(space::XXS))
        .px(px(if look.narrow {
            space::SM
        } else {
            size::BUTTON_PADDING
        }))
        .rounded(px(radius::BUTTON))
        // While it waits for keys the recorder keeps the focus fill (D-32: no rings).
        .bg(if row.recording {
            palette.focus()
        } else {
            palette.control
        })
        .text_token(BUTTON)
        // A key the system keeps from Hushpen is still the key, so only a switch dims it.
        .text_color(if !usable && !keys {
            palette.label_tertiary
        } else if row.recording {
            palette.label_selected
        } else if !row.on {
            palette.label_secondary
        } else {
            palette.label
        });
    hook::mark_disabled(&format!("settings.shortcut.{key}"), !usable);
    let mut shown = div()
        .id(hook::id("settings", &format!("shortcut.{key}.text")))
        .test_support()
        .min_w_0();
    shown = if caps {
        shown.child(key_caps(&row.shown, palette, row.on))
    } else if look.narrow {
        // "Right Alt ×2 or Right Alt+Space" breaks between the two shortcuts, not inside one.
        shown
            .text_center()
            .line_height(px(size::BUTTON_HEIGHT - 2.0 * space::XS))
            .child(row.shown.replace(" or ", " or\n"))
    } else {
        shown.truncate_tight().child(row.shown.clone())
    };
    if !row.recording && !look.narrow && !caps {
        shown = ui::tooltip_if_cut(shown, row.shown.clone());
    }
    if usable {
        let on_click = move |_: &ClickEvent, _: &mut Window, cx: &mut App| toggle(cx);
        field = field
            .track_focus(&row.focus)
            .cursor_pointer()
            .active(move |style| style.bg(palette.focus()))
            .focus_visible(move |style| style.bg(palette.focus()))
            .on_click(on_click);
    }
    let slot = row.slot;
    // A shortcut at its default has nothing to reset; the empty place keeps the fields lined up.
    let reset = if row.is_default {
        div()
            .flex_none()
            .size(px(size::BUTTON_HEIGHT))
            .into_any_element()
    } else {
        let shortcuts = shortcuts.clone();
        ui::icon_button(
            palette,
            hook::id("settings", &format!("shortcut.{key}.reset")),
            IconName::RotateCcw,
            format!("Reset {} to default", row.title),
            "Reset to default",
            &row.reset_focus,
            move |_: &mut Window, cx: &mut App| {
                shortcuts.update(cx, |shortcuts, cx| {
                    if let Err(error) = shortcuts.reset(slot, cx) {
                        log::debug!("the shortcut was not reset: {error}");
                    }
                });
            },
        )
        .into_any_element()
    };
    let switch = {
        let shortcuts = shortcuts.clone();
        let on = row.on;
        ui::switch(
            palette,
            hook::id("settings", &format!("shortcut.{key}.on")),
            row.title,
            on,
            true,
            &row.switch_focus,
            move |_: &mut Window, cx: &mut App| {
                shortcuts.update(cx, |shortcuts, cx| {
                    if let Err(error) = shortcuts.set_on(slot, !on, cx) {
                        log::debug!("the shortcut was not switched: {error}");
                    }
                });
            },
        )
    };
    let id = hook::id("settings", &format!("shortcut.row.{key}"));
    if look.stacked {
        let head = div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(
                ui::title(palette)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(row.title),
            )
            .child(reset)
            .child(switch);
        return ui::row(palette)
            .flex_col()
            .items_stretch()
            .gap(px(space::XS))
            .py(px(space::SM))
            .id(id)
            .test_support()
            .child(head)
            .child(ui::announced(field.w_full().child(shown), !usable))
            .into_any_element();
    }
    let controls = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .child(reset)
        .child(ui::announced(field.child(shown), !usable))
        .child(switch);
    let detail = look.help.then_some(row.detail);
    ui::labeled_row(palette, id, row.title, detail, controls)
}

#[cfg(test)]
mod tests {
    use super::{Part, parts_of};

    #[test]
    fn a_shortcut_comes_apart_into_its_keys() {
        let key = |text: &str| Part::Key(text.to_owned());
        assert_eq!(parts_of("Right ⌥"), [[key("Right ⌥")]]);
        assert_eq!(parts_of("⌃⌘V"), [[key("⌃"), key("⌘"), key("V")]]);
        assert_eq!(
            parts_of("Ctrl+Alt+V"),
            [[key("Ctrl"), key("Alt"), key("V")]]
        );
        assert_eq!(parts_of("⌘+"), [[key("⌘"), key("+")]]);
        assert_eq!(parts_of("Fn++"), [[key("Fn"), key("+")]]);
        assert_eq!(parts_of("+"), [[key("+")]]);
        assert_eq!(parts_of("⌃+Keypad +"), [[key("⌃"), key("Keypad +")]]);
        assert_eq!(parts_of("Ctrl+Plus"), [[key("Ctrl"), key("Plus")]]);
        assert_eq!(
            parts_of("Right ⌥ ×2 or Right ⌥+Space"),
            [
                [key("Right ⌥"), Part::Word("twice".to_owned())],
                [key("Right ⌥"), key("Space")],
            ]
        );
    }
}
