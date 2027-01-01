//! The Sync section of the Devices page. Off, it offers to start a group or to enter the key
//! of one. On, it shows the state of the last sync, the key, and the way to stop. Every control
//! has a hook id: `sync.<name>`.

use super::Sync;
use crate::hook;
use crate::theme::{self, Palette, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, Styled, Window, div,
    px,
};

const HELP: &str = "A server stores your notes and dictations sealed with the sync key and \
    cannot read them. Recordings stay on the device that made them.";

fn id(name: &str) -> gpui_kit::SharedString {
    hook::id("sync", name)
}

/// The controls at the right end of a row, with the gap of a button group.
fn controls() -> gpui_kit::Div {
    div().flex_none().flex().items_center().gap(px(space::SM))
}

pub fn render(sync: &Entity<Sync>, cx: &mut App) -> AnyElement {
    let palette = theme::palette(cx);
    let state = sync.read(cx);
    let mut rows = ui::same_width(None, || {
        if state.on() {
            return vec![
                status_row(palette, sync, state),
                key_row(palette, sync, state),
                stop_row(palette, sync, state),
            ];
        }
        let mut rows = vec![start_row(palette, sync, state)];
        if state.entering() {
            rows.push(code_row(palette, sync, state));
        }
        rows
    });
    if state.on() {
        let status = state.status();
        if status.failed {
            rows.insert(
                1,
                ui::notice_row(palette, id("problem"), status.text, Notice::Failure, None),
            );
        }
    }
    if let Some(notice) = state.notice() {
        rows.push(ui::notice_row(
            palette,
            id("notice"),
            notice.to_owned(),
            Notice::Alert,
            None,
        ));
    }
    ui::titled_section(
        palette,
        id("heading"),
        "Sync",
        ui::group(id("group"), palette, rows),
        Some((id("help"), HELP.to_owned())),
    )
}

/// Off: start a group here, or enter the key of a device that already syncs.
fn start_row(palette: Palette, sync: &Entity<Sync>, state: &Sync) -> AnyElement {
    let (enter, start) = (sync.clone(), sync.clone());
    let buttons = controls()
        .child(ui::button(
            palette,
            id("enter"),
            "Enter Sync Key",
            Kind::Plain,
            Some(&state.focus.enter),
            !state.entering(),
            move |window: &mut Window, cx: &mut App| {
                enter.update(cx, |sync, cx| sync.enter_key(window, cx))
            },
        ))
        .child(ui::button(
            palette,
            id("start"),
            "Start Sync",
            Kind::Default,
            Some(&state.focus.start),
            !state.entering(),
            move |_, cx| start.update(cx, |sync, cx| sync.create(cx)),
        ));
    ui::labeled_row(
        palette,
        id("row"),
        "Sync notes and history",
        Some("Off. Start on one device, then enter its key on the others.".to_owned()),
        buttons,
    )
}

/// The field for the key of another device, with Cancel and Join.
fn code_row(palette: Palette, sync: &Entity<Sync>, state: &Sync) -> AnyElement {
    let (cancel, join) = (sync.clone(), sync.clone());
    ui::row(palette)
        .id(id("code.row"))
        .test_support()
        .child(div().flex_1().min_w_0().child(ui::field(
            palette,
            id("code"),
            "Sync key",
            state.code_input(),
        )))
        .child(
            controls()
                .child(ui::button(
                    palette,
                    id("cancel"),
                    "Cancel",
                    Kind::Plain,
                    Some(&state.focus.cancel),
                    true,
                    move |window: &mut Window, cx: &mut App| {
                        cancel.update(cx, |sync, cx| sync.cancel_entering(window, cx))
                    },
                ))
                .child(ui::button(
                    palette,
                    id("join"),
                    "Join",
                    Kind::Default,
                    Some(&state.focus.join),
                    true,
                    move |window: &mut Window, cx: &mut App| {
                        join.update(cx, |sync, cx| sync.join(window, cx))
                    },
                )),
        )
        .into_any_element()
}

/// On: what the last sync did, and Sync Now. A failure has its own line under this row.
fn status_row(palette: Palette, sync: &Entity<Sync>, state: &Sync) -> AnyElement {
    let status = state.status();
    let detail = if status.failed {
        "The last sync did not finish.".to_owned()
    } else {
        status.text
    };
    let now = sync.clone();
    ui::labeled_row(
        palette,
        id("row"),
        "Sync notes and history",
        Some(detail),
        ui::button(
            palette,
            id("now"),
            "Sync Now",
            Kind::Plain,
            Some(&state.focus.now),
            !state.running(),
            move |_, cx| now.update(cx, |sync, cx| sync.start(cx)),
        ),
    )
}

/// The key, hidden until asked for, with the buttons that show and copy it.
fn key_row(palette: Palette, sync: &Entity<Sync>, state: &Sync) -> AnyElement {
    let (reveal, copy) = (sync.clone(), sync.clone());
    let (icon, name, tooltip) = if state.revealed() {
        (IconName::EyeOff, "Hide the sync key", "Hide")
    } else {
        (IconName::Eye, "Show the sync key", "Show")
    };
    let buttons = controls()
        .gap(px(space::XS))
        .child(ui::icon_button(
            palette,
            id("key.reveal"),
            icon,
            name.to_owned(),
            tooltip,
            &state.focus.reveal,
            move |_, cx| reveal.update(cx, |sync, cx| sync.toggle_reveal(cx)),
        ))
        .child(ui::icon_button(
            palette,
            id("key.copy"),
            IconName::Copy,
            "Copy the sync key".to_owned(),
            "Copy",
            &state.focus.copy,
            move |_, cx| copy.update(cx, |sync, cx| sync.copy_key(cx)),
        ));
    ui::fact_row(
        palette,
        id("key.row"),
        id("key"),
        "Sync key",
        state.shown_key(),
        Some(buttons.into_any_element()),
    )
}

/// Stop Syncing asks once in place: the row turns into the question with its two answers.
fn stop_row(palette: Palette, sync: &Entity<Sync>, state: &Sync) -> AnyElement {
    if !state.confirming() {
        let ask = sync.clone();
        return ui::labeled_row(
            palette,
            id("stop.row"),
            "This computer",
            Some("Stopping keeps the notes and history on every device.".to_owned()),
            ui::button(
                palette,
                id("stop"),
                "Stop Syncing",
                Kind::Plain,
                Some(&state.focus.stop),
                true,
                move |window: &mut Window, cx: &mut App| {
                    ask.update(cx, |sync, cx| sync.ask_stop(window, cx))
                },
            ),
        );
    }
    let (keep, stop) = (sync.clone(), sync.clone());
    let buttons = controls()
        .child(ui::button(
            palette,
            id("stop.keep"),
            "Keep Syncing",
            Kind::Plain,
            Some(&state.focus.keep),
            true,
            move |window: &mut Window, cx: &mut App| {
                keep.update(cx, |sync, cx| sync.keep_syncing(window, cx))
            },
        ))
        .child(ui::button(
            palette,
            id("stop.confirm"),
            "Stop Syncing",
            Kind::Default,
            Some(&state.focus.confirm),
            true,
            move |_, cx| stop.update(cx, |sync, cx| sync.stop(cx)),
        ));
    ui::labeled_row(
        palette,
        id("stop.row"),
        "Stop syncing on this computer?",
        Some("To sync again, enter the key from another device.".to_owned()),
        buttons,
    )
}
