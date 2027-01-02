//! The Devices page: the switch for models on other devices, the order of the devices that run
//! each kind of model, and the paired devices with their status. The page under the switch fades
//! and takes no input while models on other devices are off.

use super::{AddMethod, Picker, online, sheet};
use super::{Devices, WAIT_SETTING, focus, wait_seconds};
use crate::theme::{self, Palette, size, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FontFeatures, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, Rgba, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, px, svg,
};
use hushpen_core::online::Service;
use hushpen_core::remote::{Fallback, ModelKind, ONLINE, Route, Serves, Status, THIS_COMPUTER};
use hushpen_store::settings::{RemoteDevice, Transport};
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// How much of the page under the switch shows while models on other devices are off.
const OFF_OPACITY: f32 = 0.35;
/// How much of a route row shows while it is dragged.
const DRAGGED_OPACITY: f32 = 0.5;
/// The "+ Add" button of a row with the cell around it.
const ADD_GROUP: &str = "devices-add";

/// Said once, on every view, after an update took phones out of the devices.
pub fn removed_banner(
    devices: &Entity<Devices>,
    margin: gpui_kit::Pixels,
    cx: &App,
) -> Option<AnyElement> {
    let palette = theme::palette(cx);
    let state = devices.read(cx);
    if state.removed_phones.is_empty() {
        return None;
    }
    // Two lines: one notice line cuts off before it can say why.
    let gone = format!("Removed from Devices: {}", state.removed_phones.join(", "));
    let why = "The phone apps no longer run models for other computers.";
    let focus = state.focus.get("removed.ok", cx);
    let devices = devices.clone();
    let ok = ui::button(
        palette,
        hook::id("devices", "removed.ok"),
        "OK",
        Kind::Plain,
        Some(&focus),
        true,
        move |_, cx| devices.update(cx, |state, cx| state.dismiss_removed_phones(cx)),
    );
    let row = ui::icon_row(
        palette,
        IconName::Info,
        ui::title(palette).child(gone.clone()),
        Some(ui::secondary(palette).child(why).into_any_element()),
    )
    .id(hook::id("devices", "removed"))
    .test_support()
    .role(Role::Status)
    .aria_label(format!("{gone}. {why}"))
    .child(ok)
    .into_any_element();
    Some(
        div()
            .w_full()
            .flex_none()
            .px(margin)
            .pt(px(space::XS))
            .pb(px(space::SM))
            .child(ui::group(
                hook::id("devices", "removed.group"),
                palette,
                vec![row],
            ))
            .into_any_element(),
    )
}

/// What a drag of a route row carries.
#[derive(Clone)]
struct RouteDrag {
    kind: ModelKind,
    id: String,
}

#[derive(Clone)]
struct DeviceDrag {
    id: String,
    serves: Serves,
    icon: IconName,
    name: String,
}

impl DeviceDrag {
    fn accepts(&self, kind: ModelKind, ids: &[String]) -> bool {
        self.serves.contains(kind) && !ids.contains(&self.id)
    }
}

struct DragPreview {
    palette: Palette,
    icon: IconName,
    name: String,
    offset: Point<Pixels>,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        // GPUI anchors the drag at the original row's left edge, even for a wide row.
        let card = div()
            .relative()
            .left(self.offset.x + px(space::SM))
            .top(self.offset.y + px(space::SM))
            .flex()
            .items_center()
            .gap(px(space::SM))
            .px(px(space::MD))
            .py(px(space::SM))
            .rounded(px(theme::radius::GROUP))
            .border_1()
            .border_color(palette.accent_mark)
            .bg(Rgba {
                a: 1.0,
                ..palette.menu
            })
            .shadow(vec![gpui_kit::BoxShadow {
                color: palette.shadow.into(),
                offset: gpui_kit::point(px(0.0), px(space::XS)),
                blur_radius: px(space::MD),
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(ui::icon(palette, self.icon))
            .child(
                ui::value(palette)
                    .max_w(px(220.0))
                    .truncate()
                    .child(self.name.clone()),
            );
        div().child(card)
    }
}

#[derive(Clone)]
enum Target {
    RouteRow { kind: ModelKind, id: String },
    DeviceRow { id: String },
}

pub(super) struct ContextMenu {
    target: Target,
    position: Point<Pixels>,
}

impl Devices {
    pub(super) fn serves(&self, id: &str) -> Serves {
        if id == THIS_COMPUTER {
            return Serves {
                speech: !self.settings.no_local_models,
                cleanup: !self.settings.no_local_models,
            };
        }
        if let Some(device) = self.device(id) {
            return device.device.serves;
        }
        if let Some(endpoint) = self.settings.endpoints.iter().find(|e| e.id == id) {
            return endpoint.serves;
        }
        Serves {
            speech: false,
            cleanup: id == ONLINE,
        }
    }

    /// Whether a device under Your devices has + Add for the empty list of `kind`.
    fn can_fill(&self, kind: ModelKind) -> bool {
        let remote = &self.settings;
        let device = |device: &RemoteDevice| device.device.serves.contains(kind);
        remote.enabled
            && (self.serves(THIS_COMPUTER).contains(kind)
                || remote.devices.iter().any(device)
                || remote.endpoints.iter().any(|e| e.serves.contains(kind))
                || (kind == ModelKind::Cleanup
                    && self.setting(super::KEEP_ONLINE) == Some(json!(true))))
    }

    fn route_ids(&self, kind: ModelKind) -> &[String] {
        match kind {
            ModelKind::Speech => &self.settings.routes.speech,
            ModelKind::Cleanup => &self.settings.routes.cleanup,
        }
    }
}

fn drop_device(
    devices: &Entity<Devices>,
    kind: ModelKind,
    index: Option<usize>,
) -> impl Fn(&DeviceDrag, &mut Window, &mut App) + use<> {
    let devices = devices.clone();
    move |drag, _, cx| {
        devices.update(cx, |state, cx| {
            if state.settings.enabled && drag.accepts(kind, state.route_ids(kind)) {
                let _ = state.add_to_route(kind, &drag.id, index, cx);
            }
        });
        cx.stop_propagation();
    }
}

fn right_click(
    devices: &Entity<Devices>,
    target: Target,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + use<> {
    let devices = devices.clone();
    move |event, window, cx| {
        cx.stop_propagation();
        devices.update(cx, |state, cx| {
            state.menu = None;
            state.add_route_menu = None;
            state.context_menu = Some(ContextMenu {
                target: target.clone(),
                position: event.position,
            });
            window.focus(&state.focus.get("context", cx), cx);
            cx.notify();
        });
    }
}

/// A drag draws nothing at the pointer: the rows reorder under it as it moves.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub fn render(devices: &Entity<Devices>, cx: &mut App) -> impl IntoElement {
    let palette = theme::palette(cx);
    let state = devices.read(cx);
    let live = state.settings.enabled;
    let mut page = div().flex().flex_col().gap(px(space::XXXL)).w_full();
    if let Some(notice) = state.notice.clone().filter(|_| state.sheet.is_none()) {
        page = page.child(ui::group(
            hook::id("devices", "notice.group"),
            palette,
            vec![ui::notice_row(
                palette,
                hook::id("devices", "notice"),
                notice,
                Notice::Failure,
                None,
            )],
        ));
    }
    let general = ui::group(
        hook::id("devices", "general"),
        palette,
        vec![
            master_row(palette, devices, state, cx),
            no_local_row(palette, devices, state, cx),
        ],
    );
    let below = div()
        .flex()
        .flex_col()
        .gap(px(space::XXXL))
        .w_full()
        .child(route_section(
            palette,
            devices,
            state,
            ModelKind::Speech,
            cx,
        ))
        .child(route_section(
            palette,
            devices,
            state,
            ModelKind::Cleanup,
            cx,
        ))
        .child(device_section(palette, devices, state, cx))
        .child(ui::same_width(None, || {
            cleanup_options(palette, devices, state, cx)
        }));
    page.child(general)
        .child(dimmed(hook::id("devices", "dim"), live, below))
        .children(
            state
                .context_menu
                .as_ref()
                .and_then(|menu| context_menu(palette, devices, state, menu, cx)),
        )
}

/// `element` faded while `live` is off, easing to its new look as the switch turns.
fn dimmed(id: SharedString, live: bool, element: gpui_kit::Div) -> impl IntoElement {
    motion::moving(id, if live { 1.0 } else { 0.0 }, motion::BASE, move |at| {
        if at >= 1.0 {
            element
        } else {
            element.opacity(OFF_OPACITY + (1.0 - OFF_OPACITY) * at)
        }
    })
}

fn master_row(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    let on = state.settings.enabled;
    let devices = devices.clone();
    ui::toggle_row(
        palette,
        hook::id("devices", "enabled"),
        "Use models on other devices",
        "Servers run speech and cleanup for this computer.",
        on,
        &state.focus.get("enabled", cx),
        move |cx| {
            devices.update(cx, |state, cx| {
                let _ = state.set_enabled(!on, cx);
            })
        },
    )
}

/// Turning local models off means something only while other devices are in use.
fn no_local_row(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    const TITLE: &str = "Do not load models on this computer";
    let (live, on) = (state.settings.enabled, state.settings.no_local_models);
    let devices = devices.clone();
    let switch = ui::switch(
        palette,
        hook::id("devices", "noLocal"),
        TITLE,
        on,
        live,
        &state.focus.get("noLocal", cx),
        move |_, cx| {
            devices.update(cx, |state, cx| {
                let _ = state.set_no_local(!on, cx);
            })
        },
    );
    let row = ui::labeled_row(
        palette,
        hook::id("devices", "noLocal.row"),
        TITLE,
        Some("If no device answers, the dictation stops with a notice.".into()),
        switch,
    );
    dimmed(
        hook::id("devices", "noLocal.dim"),
        live,
        div().flex().flex_col().w_full().child(row),
    )
    .into_any_element()
}

/// One kind of model: the devices that run it, in the order Hushpen tries them.
fn route_section(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    kind: ModelKind,
    cx: &App,
) -> AnyElement {
    let (key, title, ids) = match kind {
        ModelKind::Speech => ("speech", "Speech to text", &state.settings.routes.speech),
        ModelKind::Cleanup => ("cleanup", "Text cleanup", &state.settings.routes.cleanup),
    };
    let route = Route::new(ids.clone(), state.settings.no_local_models);
    let mut rows: Vec<AnyElement> = route
        .ids()
        .iter()
        .filter_map(|id| route_row(palette, devices, state, kind, key, &route, id, cx))
        .collect();
    if rows.is_empty() {
        let help = if state.can_fill(kind) {
            "No device runs this. Click + Add on a device below, or drag the device here."
        } else {
            "No device runs this. Add a device or an API service below."
        };
        rows.push(ui::notice_row(
            palette,
            hook::id("devices", &format!("{key}.empty")),
            help.into(),
            Notice::Info,
            None,
        ));
    }
    let footer = (kind == ModelKind::Cleanup).then(|| {
        (
            hook::id("devices", "routes.help"),
            "Hushpen uses the first device in each list that answers.".to_owned(),
        )
    });
    let mut group = ui::group(hook::id("devices", &format!("route.{key}")), palette, rows);
    if state.settings.enabled {
        let ids = ids.clone();
        group = group
            .drag_over::<DeviceDrag>(move |style, drag, _, _| {
                if drag.accepts(kind, &ids) {
                    style
                        .border_color(palette.accent_mark)
                        .bg(palette.selection)
                } else {
                    style
                }
            })
            .on_drop::<DeviceDrag>(drop_device(devices, kind, None));
    }
    ui::titled_section(
        palette,
        hook::id("devices", &format!("heading.{key}")),
        title,
        group,
        footer,
    )
}

/// A device in a route: a grip, its kind, name, model, latency, and status, then Move up and
/// Move down. A drag of the row moves the device as the pointer passes the middle of another
/// row.
#[expect(clippy::too_many_arguments, reason = "the parts of one row")]
fn route_row(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    kind: ModelKind,
    key: &str,
    route: &Route,
    id: &str,
    cx: &App,
) -> Option<AnyElement> {
    let online = id == ONLINE;
    let endpoint = state.settings.endpoints.iter().find(|e| e.id == id);
    let device = if id == THIS_COMPUTER || online || endpoint.is_some() {
        None
    } else {
        Some(state.device(id)?)
    };
    let (name, icon) = if let Some(e) = endpoint {
        (e.name.clone(), IconName::Cloud)
    } else {
        match device {
            None if online => (online_name(state), IconName::Cloud),
            None => ("This computer".to_owned(), IconName::Laptop),
            Some(device) => (device.device.name.clone(), IconName::Server),
        }
    };
    let model = if let Some(e) = endpoint {
        match kind {
            ModelKind::Speech => &e.speech_model,
            ModelKind::Cleanup => &e.cleanup_model,
        }
        .clone()
        .unwrap_or_default()
    } else if online {
        state.online_model_name()
    } else {
        state.model(kind, device).unwrap_or_default()
    };
    let row = format!("{key}.{id}");
    let reading = if let Some(e) = endpoint {
        super::endpoint::reading(palette, state, e)
    } else if online {
        online_reading(palette, state)
    } else if id == THIS_COMPUTER {
        let first = route.ids().first().is_some_and(|first| first == id);
        Reading {
            word: if first { "Ready" } else { "Backup" },
            tone: if first {
                palette.success
            } else {
                palette.label_secondary
            },
            latency: None,
        }
    } else {
        reading(palette, state, id)
    };
    let (live, movable) = (state.settings.enabled, route.ids().len() > 1);
    let arrows = [(true, "up", "Move up"), (false, "down", "Move down")].map(|(up, way, tip)| {
        let can_move = state.settings.enabled && route.clone().move_device(id, up);
        let control = format!("{row}.{way}");
        let devices = devices.clone();
        let id = id.to_owned();
        ui::icon_button_enabled(
            palette,
            hook::id("devices", &control),
            if up {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            },
            format!("Move {name} {way}"),
            tip,
            &state.focus.get(&control, cx),
            can_move,
            move |_, cx| {
                devices.update(cx, |state, cx| {
                    let _ = state.move_device(kind, &id, up, cx);
                })
            },
        )
    });
    let mut grip = div()
        .id(hook::id("devices", &format!("{row}.grip")))
        .test_support()
        .flex_none()
        .w(px(size::NAV_ICON))
        .mr(px(-space::XS));
    if movable {
        grip = grip.child(
            svg()
                .path(IconName::GripVertical.path())
                .size(px(size::NAV_ICON))
                .text_color(palette.label_tertiary),
        );
        if live {
            grip = grip.cursor_grab();
        }
    }
    let dragged = cx.has_active_drag()
        && state
            .dragging
            .as_ref()
            .is_some_and(|(from, dragged)| *from == kind && dragged == id);
    // Where the last frame drew the row, for a release that no earlier move reached the row.
    let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let mut element = ui::row(palette)
        .id(hook::id("devices", &row))
        .test_support()
        .child(grip)
        .child(ui::icon(palette, icon))
        .child(ui::tooltip_if_cut(
            ui::title(palette)
                .id(hook::id("devices", &format!("{row}.title")))
                .test_support()
                .aria_label(name.clone())
                .min_w_0()
                .truncate()
                .child(name.clone()),
            name,
        ))
        .children(online.then(|| online_badge(palette, &row)))
        .child(model_cell(palette, &row, model))
        .child(latency_cell(palette, &row, reading.latency))
        .child(status_cell(palette, &row, &reading).w(px(size::DEVICE_STATUS_WIDTH)))
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(size::MODEL_ICON_GAP))
                .children(arrows),
        )
        .child(
            canvas(
                {
                    let area = Rc::clone(&area);
                    move |bounds, _, _| area.set(bounds)
                },
                |_, (), _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
    if dragged {
        element = element.opacity(DRAGGED_OPACITY);
    }
    if live {
        let index = route.ids().iter().position(|item| item == id);
        element = element
            .on_mouse_down(
                MouseButton::Right,
                right_click(
                    devices,
                    Target::RouteRow {
                        kind,
                        id: id.to_owned(),
                    },
                ),
            )
            .on_drop::<DeviceDrag>(drop_device(devices, kind, index));
        let (target, over) = (devices.clone(), id.to_owned());
        // Every row of every route hears each move of a drag, so a row acts only on a drag of its
        // own route that is over it.
        let place = Rc::new(
            move |drag: &RouteDrag, pointer: Point<Pixels>, row: Bounds<Pixels>, cx: &mut App| {
                if drag.kind != kind || drag.id == over || !row.contains(&pointer) {
                    return;
                }
                let below = pointer.y > row.center().y;
                target.update(cx, |state, cx| {
                    let _ = state.drag_over(kind, &drag.id, &over, below, cx);
                });
            },
        );
        element = element.on_drag_move::<RouteDrag>({
            let place = Rc::clone(&place);
            move |event, _, cx| {
                let drag = event.drag(cx).clone();
                place(&drag, event.event.position, event.bounds, cx);
            }
        });
        // A pointer that jumps from the pick-up to the drop reports no move over the target
        // after the drag starts, so the release counts as the last move.
        element = element.on_drop::<RouteDrag>(move |drag, window, cx| {
            place(drag, window.mouse_position(), area.get(), cx);
        });
    }
    if live && movable {
        let source = devices.clone();
        let value = RouteDrag {
            kind,
            id: id.to_owned(),
        };
        element = element.on_drag(value, move |drag, _, _, cx| {
            source.update(cx, |state, cx| {
                state.dragging = Some((drag.kind, drag.id.clone()));
                cx.notify();
            });
            cx.new(|_| NoPreview)
        });
    }
    Some(element.into_any_element())
}

/// The model the device of the row `row` runs, at `<row>.model`. A long name shows whole in the
/// tooltip.
fn model_cell(palette: Palette, row: &str, model: String) -> impl IntoElement {
    let cell = ui::value(palette)
        .id(hook::id("devices", &format!("{row}.model")))
        .test_support()
        .aria_label(model.clone())
        .flex_1()
        .min_w_0()
        .text_right()
        .truncate()
        .child(model.clone());
    ui::tooltip_if_cut(cell, model)
}

/// Every paired device, with Add Device at the end of the heading and Details on each row.
fn device_section(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    let add = {
        let devices = devices.clone();
        move |_: &mut Window, cx: &mut App| {
            devices.update(cx, |state, cx| {
                state.focus.opened_by(focus::ADD);
                state.open_add(cx);
            })
        }
    };
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .pr(px(size::ROW_PADDING))
        .child(ui::heading(
            palette,
            hook::id("devices", "heading.devices"),
            "Your devices",
        ))
        .child(ui::same_width(None, || {
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(super::endpoint::add_button(palette, devices, cx))
                .child(ui::button(
                    palette,
                    hook::id("devices", "add"),
                    "Add Device",
                    Kind::Plain,
                    Some(&state.focus.get(focus::ADD, cx)),
                    true,
                    add,
                ))
        }));
    let mut rows = vec![this_computer_row(palette, devices, state, cx)];
    rows.extend(
        state
            .settings
            .devices
            .iter()
            .map(|device| device_row(palette, devices, state, device, cx)),
    );
    rows.extend(
        state
            .settings
            .endpoints
            .iter()
            .map(|e| super::endpoint::row(palette, devices, e, cx)),
    );
    if state.has_online() || state.setting(super::KEEP_ONLINE) == Some(json!(true)) {
        rows.push(online_row(palette, devices, state, cx));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS + space::XXS))
        .w_full()
        .child(header)
        .child(ui::group(hook::id("devices", "list"), palette, rows))
        .into_any_element()
}

fn this_computer_row(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    let off = state.settings.no_local_models;
    let subtitle = if off {
        "Local models off"
    } else if cfg!(target_os = "macos") {
        "This Mac"
    } else {
        hushpen_core::os::Os::current().name()
    };
    let reading = Reading {
        word: if off { "Off" } else { "Ready" },
        tone: if off {
            palette.label_secondary
        } else {
            palette.success
        },
        latency: None,
    };
    let row = "device.this-computer";
    let element = ui::row(palette)
        .id(hook::id("devices", row))
        .test_support()
        .child(ui::icon(palette, IconName::Laptop))
        .child(ui::named_lines(
            palette,
            hook::id("devices", "device.this-computer.title"),
            "This computer".to_owned(),
            Some((
                hook::id("devices", "device.this-computer.route"),
                subtitle.into(),
            )),
        ))
        .child(latency_cell(palette, row, None))
        .child(device_status(
            palette,
            devices,
            state,
            THIS_COMPUTER,
            &reading,
            cx,
        ))
        .child(div().flex_none().w(px(size::BUTTON_HEIGHT)));
    device_actions(
        element,
        devices,
        state,
        THIS_COMPUTER.into(),
        palette,
        IconName::Laptop,
        "This computer".into(),
    )
}

fn device_row(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    device: &RemoteDevice,
    cx: &App,
) -> AnyElement {
    let id = device.device.id.clone();
    let row = format!("device.{id}");
    let control = format!("{row}.info");
    let reading = reading(palette, state, &id);
    let row_id = id.clone();
    let open = {
        let (devices, control) = (devices.clone(), control.clone());
        move |window: &mut Window, cx: &mut App| {
            devices.update(cx, |state, cx| {
                state.focus.opened_by(&control);
                state.open_detail(&id, window, cx);
            })
        }
    };
    let element = ui::row(palette)
        .id(hook::id("devices", &row))
        .test_support()
        .child(ui::icon(palette, IconName::Server))
        .child(ui::named_lines(
            palette,
            hook::id("devices", &format!("{row}.title")),
            device.device.name.clone(),
            matches!(device.transport, Transport::Ssh { tunnel: true, .. }).then(|| {
                (
                    hook::id("devices", &format!("{row}.route")),
                    "Through SSH".into(),
                )
            }),
        ))
        .child({
            let key = format!("{row}.share");
            let (devices, id) = (devices.clone(), row_id.clone());
            ui::button(
                palette,
                hook::id("devices", &key),
                "Share",
                Kind::Plain,
                Some(&state.focus.get(&key, cx)),
                state.settings.enabled && !state.busy,
                move |window, cx| {
                    devices.update(cx, |state, cx| {
                        state.focus.opened_by(&key);
                        state.open_share(&id, window, cx);
                    })
                },
            )
        })
        .child(latency_cell(palette, &row, reading.latency))
        .child(device_status(
            palette, devices, state, &row_id, &reading, cx,
        ))
        .child(ui::icon_button_enabled(
            palette,
            hook::id("devices", &control),
            IconName::Info,
            format!("{} details", device.device.name),
            "Details",
            &state.focus.get(&control, cx),
            state.settings.enabled,
            open,
        ));
    device_actions(
        element,
        devices,
        state,
        row_id,
        palette,
        IconName::Server,
        device.device.name.clone(),
    )
}

pub(super) fn device_actions(
    element: impl StatefulInteractiveElement + IntoElement + Styled,
    devices: &Entity<Devices>,
    state: &Devices,
    id: String,
    palette: Palette,
    icon: IconName,
    name: String,
) -> AnyElement {
    if !state.settings.enabled {
        return element.into_any_element();
    }
    let target = devices.clone();
    let serves = state.serves(&id);
    let element = element.on_mouse_down(
        MouseButton::Right,
        right_click(devices, Target::DeviceRow { id: id.clone() }),
    );
    if !serves.speech && !serves.cleanup {
        return element.into_any_element();
    }
    element
        .cursor_grab()
        .on_drag(
            DeviceDrag {
                id: id.clone(),
                serves,
                name,
                icon,
            },
            move |drag, offset, _, cx| {
                cx.new(|_| DragPreview {
                    palette,
                    icon: drag.icon,
                    name: drag.name.clone(),
                    offset,
                })
            },
        )
        .on_hover(move |inside, _, cx| {
            target.update(cx, |state, cx| {
                if *inside {
                    state.hovered_device = Some(id.clone());
                } else if state.hovered_device.as_ref() == Some(&id) {
                    state.hovered_device = None;
                }
                cx.notify();
            });
        })
        .into_any_element()
}

pub(super) fn device_status(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    id: &str,
    reading: &Reading,
    cx: &App,
) -> AnyElement {
    let row = format!("device.{id}");
    let open = state.add_route_menu.as_deref() == Some(id);
    let serves = state.serves(id);
    let missing_speech =
        serves.speech && !state.settings.routes.speech.iter().any(|item| item == id);
    let missing_cleanup =
        serves.cleanup && !state.settings.routes.cleanup.iter().any(|item| item == id);
    let width = px(size::DEVICE_STATUS_WIDTH);
    // An empty list needs a device, so its + Add waits for no pointer and Tab reaches it.
    let empty = |ids: &[String]| {
        Route::new(ids.to_vec(), state.settings.no_local_models)
            .ids()
            .is_empty()
    };
    let needed = missing_speech && empty(&state.settings.routes.speech)
        || missing_cleanup && empty(&state.settings.routes.cleanup);
    if !state.settings.enabled
        || (!open && !needed && state.hovered_device.as_deref() != Some(id))
        || !(missing_speech || missing_cleanup)
    {
        return status_cell(palette, &row, reading)
            .w(width)
            .into_any_element();
    }
    let key = format!("{row}.add");
    let focus = state.focus.get(&key, cx);
    let button = div()
        .id(hook::id("devices", &key))
        .test_support()
        .track_focus(&focus)
        .role(Role::Button)
        .aria_label("+ Add")
        .flex_none()
        .w(width)
        .flex()
        .justify_end()
        .items_center()
        .rounded(px(theme::radius::BUTTON))
        .focus_visible(move |style| style.bg(palette.focus()))
        .cursor_pointer()
        .group(ADD_GROUP)
        .on_click({
            let (devices, id, focus) = (devices.clone(), id.to_owned(), focus.clone());
            move |_, window, cx| {
                cx.stop_propagation();
                devices.update(cx, |state, cx| {
                    if missing_speech && missing_cleanup {
                        state.menu = None;
                        state.context_menu = None;
                        state.add_route_menu = (!open).then(|| id.clone());
                        window.focus(&focus, cx);
                        cx.notify();
                    } else {
                        let kind = if missing_speech {
                            ModelKind::Speech
                        } else {
                            ModelKind::Cleanup
                        };
                        let _ = state.add_to_route(kind, &id, None, cx);
                    }
                });
            }
        })
        .child(
            div()
                .id(hook::id("devices", &format!("{key}.face")))
                .relative()
                .child(ui::hover_fill(
                    &hook::id("devices", &key),
                    palette.hover(),
                    theme::radius::BUTTON,
                ))
                .flex()
                .items_center()
                .h(px(size::BUTTON_HEIGHT))
                .px(px(size::BUTTON_PADDING))
                .rounded(px(theme::radius::BUTTON))
                .bg(palette.control)
                // The cell is wider than the button, so the press shows on the button.
                .group_active(ADD_GROUP, move |style| style.bg(palette.focus()))
                .child("+ Add"),
        );
    if !open {
        return button.into_any_element();
    }
    row_menu(
        devices,
        state,
        id,
        "addRoute",
        cx,
        &[
            Action::Add(ModelKind::Speech),
            Action::Add(ModelKind::Cleanup),
            Action::Both,
        ],
    )
    .under(palette, hook::id("devices", &key), button, &focus)
}

#[derive(Clone, Copy)]
enum Action {
    Top(ModelKind),
    Up(ModelKind),
    Down(ModelKind),
    Add(ModelKind),
    Remove(ModelKind),
    Both,
    SetNoLocal(bool),
    Details,
    Share,
    Forget,
    Separator,
}

impl Action {
    fn run(self, state: &mut Devices, id: &str, window: &mut Window, cx: &mut Context<Devices>) {
        match self {
            Self::Top(kind) => {
                let _ = state.move_device_to(kind, id, 0, cx);
            }
            Self::Up(kind) | Self::Down(kind) => {
                let _ = state.move_device(kind, id, matches!(self, Self::Up(_)), cx);
            }
            Self::Add(kind) => {
                let _ = state.add_to_route(kind, id, None, cx);
            }
            Self::Remove(kind) => {
                let _ = state.remove_from_route(kind, id, cx);
            }
            Self::SetNoLocal(disabled) => {
                let _ = state.set_no_local(disabled, cx);
            }
            Self::Both => {
                let mut next = state.settings.clone();
                for ids in [&mut next.routes.speech, &mut next.routes.cleanup] {
                    let mut route = Route::new(ids.clone(), next.no_local_models);
                    route.insert_at(id.to_owned(), route.ids().len());
                    *ids = route.ids().to_vec();
                }
                let _ = state.save(next, cx);
            }
            Self::Forget if id == ONLINE => {
                let _ = state.remove_online(cx);
            }
            Self::Details | Self::Forget | Self::Share => {
                state.focus.opened_by(&format!("device.{id}.info"));
                if id == ONLINE {
                    state.select_method(AddMethod::Online, cx);
                } else if let Some(ep) = state
                    .settings
                    .endpoints
                    .iter()
                    .find(|e| e.id == id)
                    .cloned()
                {
                    state.open_endpoint(Some(&ep), window, cx);
                } else if matches!(self, Self::Share) {
                    state.open_share(id, window, cx);
                } else {
                    state.open_detail(id, window, cx);
                    state.forgetting = matches!(self, Self::Forget);
                }
            }
            Self::Separator => {}
        }
    }
}

fn row_menu(
    devices: &Entity<Devices>,
    state: &Devices,
    id: &str,
    prefix: &str,
    cx: &App,
    actions: &[Action],
) -> ui::Menu {
    let target = devices.clone();
    let mut menu = ui::Menu::new(hook::id("devices", prefix), move |cx| {
        target.update(cx, |state, cx| {
            state.add_route_menu = None;
            state.context_menu = None;
            cx.notify();
        });
    });
    for &action in actions {
        let (key, label) = match action {
            Action::Top(_) => ("top", "Move to top"),
            Action::Up(_) => ("up", "Move up"),
            Action::Down(_) => ("down", "Move down"),
            Action::Add(ModelKind::Speech) => ("addSpeech", "Add to Speech to text"),
            Action::Add(ModelKind::Cleanup) => ("addCleanup", "Add to Text cleanup"),
            Action::Remove(ModelKind::Speech) => ("removeSpeech", "Remove from Speech to text"),
            Action::Remove(ModelKind::Cleanup) => ("removeCleanup", "Remove from Text cleanup"),
            Action::Both => ("both", "Add to both"),
            Action::SetNoLocal(true) => ("disableLocal", "Disable models on this computer"),
            Action::SetNoLocal(false) => ("allowLocal", "Allow models on this computer"),
            Action::Details => ("details", "Details"),
            Action::Share => ("share", "Share"),
            Action::Forget => ("forget", "Forget"),
            Action::Separator => {
                menu = menu.separator();
                continue;
            }
        };
        let key = format!("{prefix}.{key}");
        let (devices, id) = (devices.clone(), id.to_owned());
        menu = menu.option(
            hook::id("devices", &key),
            label,
            None,
            false,
            &state.focus.get(&key, cx),
            move |window, cx| {
                devices.update(cx, |state, cx| action.run(state, &id, window, cx));
            },
        );
    }
    menu
}

fn context_menu(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    menu: &ContextMenu,
    cx: &App,
) -> Option<AnyElement> {
    let mut actions = Vec::new();
    let id = match &menu.target {
        Target::RouteRow { kind, id } => {
            let route = Route::new(
                state.route_ids(*kind).to_vec(),
                state.settings.no_local_models,
            );
            let index = route.ids().iter().position(|item| item == id)?;
            if index > 0 {
                actions.extend([Action::Top(*kind), Action::Up(*kind)]);
            }
            if index + 1 < route.ids().len() {
                actions.push(Action::Down(*kind));
            }
            if !actions.is_empty() {
                actions.push(Action::Separator);
            }
            actions.push(Action::Remove(*kind));
            if id != THIS_COMPUTER {
                actions.push(Action::Details);
            }
            id
        }
        Target::DeviceRow { id } => {
            for kind in [ModelKind::Speech, ModelKind::Cleanup] {
                if state.serves(id).contains(kind) {
                    actions.push(if state.route_ids(kind).contains(id) {
                        Action::Remove(kind)
                    } else {
                        Action::Add(kind)
                    });
                }
            }
            if !actions.is_empty() {
                actions.push(Action::Separator);
            }
            if id == THIS_COMPUTER {
                actions.push(Action::SetNoLocal(!state.settings.no_local_models));
            } else {
                actions.push(Action::Details);
                if state.device(id).is_some() {
                    actions.push(Action::Share);
                }
                actions.push(Action::Forget);
            }
            id
        }
    };
    (!actions.is_empty()).then(|| {
        row_menu(devices, state, id, "context", cx, &actions).at(
            palette,
            menu.position,
            &state.focus.get("context", cx),
        )
    })
}

/// What a row says about a device: its status word, the color of the word, and the time of the
/// last answer.
pub(super) struct Reading {
    pub word: &'static str,
    pub tone: Rgba,
    pub latency: Option<u32>,
}

pub(super) fn reading(palette: Palette, state: &Devices, id: &str) -> Reading {
    // The last answer stays until the next probe replaces it (Devices probes again every
    // REPROBE while the page shows), so a row never falls back to "Checking".
    let health = state.health.get(id).cloned().unwrap_or_default();
    let (word, tone) = match health.status {
        Status::Ready => ("Ready", palette.success),
        Status::Asleep => ("Models unloaded", palette.label_secondary),
        Status::Unreachable => ("Not reachable", palette.error),
        Status::Unknown if state.settings.enabled => ("Checking", palette.label_secondary),
        Status::Unknown => ("Not checked", palette.label_tertiary),
    };
    Reading {
        word,
        tone,
        latency: health.latency_ms,
    }
}

/// The status word of the row `row`, at `<row>.status`.
pub(super) fn status_cell(
    palette: Palette,
    row: &str,
    reading: &Reading,
) -> impl IntoElement + Styled + use<> {
    ui::value(palette)
        .id(hook::id("devices", &format!("{row}.status")))
        .test_support()
        .role(Role::Status)
        .aria_label(reading.word)
        .text_right()
        .text_color(reading.tone)
        .child(reading.word)
}

/// The latency of the row `row` in tabular digits, at `<row>.latency`, so the column holds still.
pub(super) fn latency_cell(palette: Palette, row: &str, latency: Option<u32>) -> impl IntoElement {
    let text = latency.map(|ms| format!("{ms} ms")).unwrap_or_default();
    ui::value(palette)
        .id(hook::id("devices", &format!("{row}.latency")))
        .test_support()
        .aria_label(text.clone())
        .w(px(size::DEVICE_LATENCY_WIDTH))
        .text_right()
        .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
        .child(text)
}

/// The name of online cleanup in the lists: the service, such as OpenRouter.
fn online_name(state: &Devices) -> String {
    match state.online_service_saved() {
        Service::Custom => "Online service".into(),
        service => service.label().to_owned(),
    }
}

/// Online cleanup is Ready once it has what a request needs. The time is its last cleanup.
fn online_reading(palette: Palette, state: &Devices) -> Reading {
    let (word, tone) = if state.online_ready() {
        ("Ready", palette.success)
    } else {
        ("Not set up", palette.error)
    };
    Reading {
        word,
        tone,
        latency: state.online.speeds.get(&state.online_model()).copied(),
    }
}

/// The "Online" tag after the name of online cleanup, at `<row>.badge`.
fn online_badge(palette: Palette, row: &str) -> impl IntoElement {
    let mut tint = palette.label_secondary;
    tint.a = 0.16;
    ui::secondary(palette)
        .id(hook::id("devices", &format!("{row}.badge")))
        .test_support()
        .role(Role::Status)
        .aria_label("Online")
        .flex_none()
        .px(px(space::XS + space::XXS))
        .rounded(px(crate::theme::radius::BUTTON))
        .bg(tint)
        .child("Online")
}

/// Online cleanup in Your devices, with Details that open its setup.
fn online_row(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    let row = "device.online";
    let control = format!("{row}.info");
    let reading = online_reading(palette, state);
    let name = online_name(state);
    let open = {
        let (devices, control) = (devices.clone(), control.clone());
        move |_: &mut Window, cx: &mut App| {
            devices.update(cx, |state, cx| {
                state.focus.opened_by(&control);
                state.select_method(AddMethod::Online, cx);
            })
        }
    };
    let element = ui::row(palette)
        .id(hook::id("devices", row))
        .test_support()
        .child(ui::icon(palette, IconName::Cloud))
        .child(ui::named_lines(
            palette,
            hook::id("devices", &format!("{row}.title")),
            name.clone(),
            Some((
                hook::id("devices", &format!("{row}.route")),
                "Text cleanup only".into(),
            )),
        ))
        .child(latency_cell(palette, row, reading.latency))
        .child(device_status(palette, devices, state, ONLINE, &reading, cx))
        .child(ui::icon_button_enabled(
            palette,
            hook::id("devices", &control),
            IconName::Info,
            format!("{name} details"),
            "Details",
            &state.focus.get(&control, cx),
            state.settings.enabled,
            open,
        ));
    device_actions(
        element,
        devices,
        state,
        ONLINE.to_owned(),
        palette,
        IconName::Cloud,
        name,
    )
}

/// The wait times a server or online cleanup can get, in ms.
const WAITS: [u64; 6] = [6_000, 10_000, 20_000, 30_000, 60_000, 0];
/// When this computer's cleanup model leaves memory: Auto follows Settings > Engine.
const UNLOADS: [(&str, &str); 6] = [
    ("auto", "Same rule as the speech model"),
    ("0", "Keep loaded"),
    ("5", "After 5 min idle"),
    ("15", "After 15 min idle"),
    ("30", "After 30 min idle"),
    ("60", "After 1 hour idle"),
];

fn fallback_label(rule: Fallback) -> &'static str {
    match rule {
        Fallback::Next => "Try the next device",
        Fallback::ThisComputer => "Use this computer",
        Fallback::Skip => "Skip cleanup",
    }
}

/// How long a server or online cleanup waits, what a failure does, and when this computer's
/// cleanup model leaves memory, with what that saves.
fn cleanup_options(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    let wait = state.storage.settings.millis(WAIT_SETTING).as_millis() as u64;
    let custom = state.wait_custom_open || !WAITS.contains(&wait);
    let local = state.settings.local_models_allowed();
    let rule = Fallback::parse(
        state
            .setting("cleanup.fallback")
            .as_ref()
            .and_then(Value::as_str),
    );
    let rule = if !local && rule == Fallback::ThisComputer {
        Fallback::Next
    } else {
        rule
    };
    let choose = |key: &'static str, value: Value| {
        let devices = devices.clone();
        move |_: &mut Window, cx: &mut App| {
            devices.update(cx, |state, cx| {
                if key == WAIT_SETTING {
                    state.wait_custom_open = false;
                }
                state.set_setting(key, value.clone(), cx);
            })
        }
    };
    let menu = |picker: Picker,
                list: &str,
                options: Vec<(String, String, bool, Value)>,
                key: &'static str| {
        (state.menu == Some(picker)).then(|| {
            options.into_iter().fold(
                ui::Menu::new(hook::id("devices", list), sheet::close_menu(devices)),
                |menu, (option, label, chosen, value)| {
                    menu.option(
                        hook::id("devices", &option),
                        label,
                        None,
                        chosen,
                        &state.focus.get(&option, cx),
                        choose(key, value),
                    )
                },
            )
        })
    };
    let seconds = |ms: u64| match ms {
        0 => "No limit".to_owned(),
        _ => format!("{} s", ms / 1000),
    };
    let wait_menu = menu(
        Picker::Wait,
        "wait.list",
        WAITS
            .into_iter()
            .map(|ms| {
                (
                    format!("wait.{ms}"),
                    seconds(ms),
                    !custom && ms == wait,
                    json!(ms),
                )
            })
            .collect(),
        WAIT_SETTING,
    )
    .map(|menu| {
        let devices = devices.clone();
        menu.option(
            hook::id("devices", "wait.custom"),
            "Custom",
            None,
            custom,
            &state.focus.get("wait.custom", cx),
            move |window, cx| {
                let field = devices.update(cx, |state, cx| {
                    state.wait_custom_open = true;
                    cx.notify();
                    state.wait_input.clone()
                });
                // The menu returns focus to its button after the choice callback.
                window.defer(cx, move |window, cx| {
                    field.update(cx, |input, cx| {
                        input.set_value(wait_seconds(wait), window, cx);
                        input.focus(window, cx);
                        input.select_all(window, cx);
                    });
                })
            },
        )
    });
    let toggle_wait = sheet::toggle(devices, Picker::Wait);
    let wait_focus = state.focus.get("wait", cx);
    let controls = div()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .children(custom.then(|| {
            div()
                .w(px(72.0))
                .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
                .child(
                    ui::field(
                        palette,
                        hook::id("devices", "wait.customInput"),
                        "Cleanup timeout in seconds",
                        &state.wait_input,
                    )
                    .disabled(!state.settings.enabled),
                )
        }))
        .child(ui::pop_up(
            palette,
            ui::PopUp {
                id: hook::id("devices", "wait"),
                label: "Cleanup timeout",
                current: if custom {
                    "Custom".to_owned()
                } else {
                    seconds(wait)
                },
                enabled: state.settings.enabled,
                focus: &wait_focus,
                menu: wait_menu,
            },
            {
                let focus = wait_focus.clone();
                move |window, cx| {
                    window.focus(&focus, cx);
                    toggle_wait(cx);
                }
            },
        ));
    let fallback_menu = menu(
        Picker::Fallback,
        "fallback.list",
        Fallback::ALL
            .iter()
            .filter(|&&each| local || each != Fallback::ThisComputer)
            .map(|&each| {
                let label = fallback_label(each).to_owned();
                (
                    format!("fallback.{}", each.key()),
                    label,
                    each == rule,
                    json!(each.key()),
                )
            })
            .collect(),
        "cleanup.fallback",
    );
    let unload_row = || {
        let unload = match state.setting("cleanup.llm.unloadMinutes") {
            Some(Value::Number(count)) => count.to_string(),
            _ => "auto".to_owned(),
        };
        let unload_label = UNLOADS.iter().find(|(key, _)| *key == unload).map_or_else(
            || format!("After {unload} min idle"),
            |(_, label)| (*label).to_owned(),
        );
        let unload_menu = menu(
            Picker::Unload,
            "unload.list",
            UNLOADS
                .iter()
                .map(|&(key, label)| {
                    let value = key
                        .parse::<u64>()
                        .map_or(json!("auto"), |count| json!(count));
                    (
                        format!("unload.{key}"),
                        label.to_owned(),
                        key == unload,
                        value,
                    )
                })
                .collect(),
            "cleanup.llm.unloadMinutes",
        );
        let memory = state.local_cleanup_mb().map_or_else(
            || "When this computer's cleanup model leaves memory".to_owned(),
            |mb| format!("This computer uses about {mb} MB for cleanup while it is loaded"),
        );
        ui::menu_row(
            palette,
            &memory,
            ui::PopUp {
                id: hook::id("devices", "unload"),
                label: "Unload this computer's model",
                current: unload_label,
                enabled: state.settings.enabled,
                focus: &state.focus.get("unload", cx),
                menu: unload_menu,
            },
            sheet::toggle(devices, Picker::Unload),
        )
    };
    let mut rows = vec![
        ui::labeled_row(
            palette,
            hook::id("devices", "wait.row"),
            "Cleanup timeout",
            Some("How long to wait for server or online cleanup before giving up".to_owned()),
            controls,
        ),
        ui::menu_row(
            palette,
            "Retries up to 3 times first, then falls back",
            ui::PopUp {
                id: hook::id("devices", "fallback"),
                label: "If cleanup fails",
                current: fallback_label(rule).to_owned(),
                enabled: state.settings.enabled,
                focus: &state.focus.get("fallback", cx),
                menu: fallback_menu,
            },
            sheet::toggle(devices, Picker::Fallback),
        ),
    ];
    if state.settings.local_allowed_for(ModelKind::Cleanup) || rule == Fallback::ThisComputer {
        rows.push(unload_row());
    }
    if state.has_online() {
        rows.push(ui::notice_row(
            palette,
            hook::id("devices", "cleanup.privacy"),
            online::privacy_note(state.online_service_saved()),
            Notice::Info,
            None,
        ));
    }
    ui::titled_section(
        palette,
        hook::id("devices", "heading.cleanupOptions"),
        "Cleanup options",
        ui::group(hook::id("devices", "cleanupOptions"), palette, rows),
        Some((
            hook::id("devices", "cleanupOptions.help"),
            online::MEMORY_NOTE.to_owned(),
        )),
    )
}
