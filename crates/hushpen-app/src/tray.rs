//! The tray icon and its menu: Start or Stop dictation, Paste last transcript, Record a meeting,
//! Show Hushpen, Settings, About Hushpen, and Quit.
//!
//! Each entry is a GPUI action. [`register_actions`] turns the actions into what a click in the
//! app would do: the flow bar's click (so a refused start shows its reason on the bar), the
//! pipeline's `PasteLast` event, and the main window and view changes.

use crate::actions::{
    HideHushpen, PasteLastTranscript, QuitHushpen, RecordMeeting, ShowAbout, ShowHushpen,
    ShowSettings, ToggleDictation,
};
use crate::controller::Controller;
use crate::flow_bar::FlowBar;
use crate::hook;
use crate::main_window;
use crate::meetings::Meetings;
use crate::shell::Shell;
use crate::views::View;
use gpui_kit::{
    Action, AnyWindowHandle, App, Entity, Image, ImageFormat, MenuItem, WeakEntity,
    WindowAppearance,
};
use gpui_tray::{Icon, Tray};
use hushpen_core::dictation::{AppEvent, State};
use hushpen_core::meeting;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;

#[cfg(test)]
mod tests;

const TITLE: &str = "Hushpen";

/// Black glyph, for a light panel.
const GLYPH_BLACK: &[u8] = include_bytes!("../../../assets/hushpen-tray-dark.png");
/// White glyph, for a dark panel.
const GLYPH_WHITE: &[u8] = include_bytes!("../../../assets/hushpen-tray-light.png");
/// The macOS menu bar glyph, the app icon's lady with no pen: black on clear at 2x, 16 points
/// tall (32 pixels), shown as a template image.
const MENU_BAR_GLYPH: &[u8] = include_bytes!("../../../assets/hushpen-menubar-lady.png");

/// One entry of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Dictation,
    PasteLast,
    Meeting,
    Show,
    Settings,
    About,
    Quit,
}

/// What the words of the menu follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Now {
    pub listening: bool,
    /// A meeting is being recorded.
    pub recording: bool,
    /// The call that can be recorded.
    pub call: Option<meeting::App>,
}

impl Item {
    pub const ALL: [Item; 7] = [
        Item::Dictation,
        Item::PasteLast,
        Item::Meeting,
        Item::Show,
        Item::Settings,
        Item::About,
        Item::Quit,
    ];

    /// The first entry flips while a dictation is listening, so one entry starts and stops.
    /// The meeting entry does the same, and names the call that is on.
    pub fn label(self, now: Now) -> String {
        let label = match (self, now.call) {
            (Item::Dictation, _) if now.listening => "Stop dictation",
            (Item::Dictation, _) => "Start dictation",
            (Item::PasteLast, _) => "Paste last transcript",
            (Item::Meeting, _) if now.recording => "Stop recording",
            (Item::Meeting, Some(app)) => return format!("Record this {}", app.noun()),
            (Item::Meeting, None) => "Record a meeting",
            (Item::Show, _) => "Show Hushpen",
            (Item::Settings, _) => "Settings",
            (Item::About, _) => "About Hushpen",
            (Item::Quit, _) => "Quit",
        };
        label.to_owned()
    }

    fn name(self) -> &'static str {
        match self {
            Item::Dictation => "toggle-dictation",
            Item::PasteLast => "paste-last",
            Item::Meeting => "record-meeting",
            Item::Show => "show",
            Item::Settings => "settings",
            Item::About => "about",
            Item::Quit => "quit",
        }
    }

    fn action(self) -> Box<dyn Action> {
        match self {
            Item::Dictation => Box::new(ToggleDictation),
            Item::PasteLast => Box::new(PasteLastTranscript),
            Item::Meeting => Box::new(RecordMeeting),
            Item::Show => Box::new(ShowHushpen),
            Item::Settings => Box::new(ShowSettings),
            Item::About => Box::new(ShowAbout),
            Item::Quit => Box::new(QuitHushpen),
        }
    }
}

/// The menu for the pipeline as it is now. There are no separators, so a menu reader sees the
/// seven entries and nothing else.
pub fn menu_items(now: Now) -> Vec<MenuItem> {
    Item::ALL
        .into_iter()
        .map(|item| MenuItem::Action {
            name: item.label(now).into(),
            action: item.action(),
            os_action: None,
            checked: false,
            disabled: false,
        })
        .collect()
}

/// Runs the entry with this hook id the way a click on it in the tray menu does: its action goes
/// through GPUI's dispatch, as the tray host sends it.
#[cfg(any(test, feature = "test-automation"))]
pub fn click(id: &str, cx: &mut App) -> Result<(), String> {
    let item = Item::ALL
        .into_iter()
        .find(|item| item.name() == id)
        .ok_or_else(|| {
            let ids: Vec<&str> = Item::ALL.iter().map(|item| item.name()).collect();
            format!("'{id}' is not a tray entry; use one of: {}", ids.join(", "))
        })?;
    cx.dispatch_action(item.action().as_ref());
    Ok(())
}

/// The menu as the test hook reports it.
pub fn menu_json(now: Now, created: bool) -> Value {
    json!({
        "created": created,
        "listening": now.listening,
        "recording": now.recording,
        "items": Item::ALL
            .iter()
            .map(|item| json!({"label": item.label(now), "id": item.name()}))
            .collect::<Vec<_>>(),
    })
}

pub fn now(controller: &Entity<Controller>, meetings: &Entity<Meetings>, cx: &App) -> Now {
    let meetings = meetings.read(cx);
    Now {
        listening: controller.read(cx).state() == State::Listening,
        recording: meetings.recording(),
        call: meetings.open_call(),
    }
}

/// Which glyph reads on the panel. macOS gets the menu bar glyph as a template image, which the
/// system tints for Light and Dark; Linux panels do not tint, so a dark panel gets the white glyph.
pub fn glyph_for(appearance: WindowAppearance) -> &'static [u8] {
    if hushpen_core::os::Os::current() == hushpen_core::os::Os::Mac {
        return MENU_BAR_GLYPH;
    }
    match appearance {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => GLYPH_WHITE,
        WindowAppearance::Light | WindowAppearance::VibrantLight => GLYPH_BLACK,
    }
}

/// The text next to the icon. macOS draws a status item title beside the glyph, so the menu bar
/// gets none; a Linux StatusNotifier item uses it only as its name.
pub fn panel_title() -> Option<&'static str> {
    (hushpen_core::os::Os::current() != hushpen_core::os::Os::Mac).then_some(TITLE)
}

fn icon_for(appearance: WindowAppearance, cx: &App) -> Option<Icon> {
    let image = Image::from_bytes(ImageFormat::Png, glyph_for(appearance).to_vec());
    let builder = Icon::from_gpui(&image, cx);
    // The glyph is 32 pixels tall, drawn at 2x (16 points). The template flag lets macOS
    // tint it for a Light or Dark menu bar; without it the glyph stays black.
    #[cfg(target_os = "macos")]
    let built = builder
        .scale_factor(2.0)
        .template(true)
        .build()
        .and_then(named);
    #[cfg(not(target_os = "macos"))]
    let built = builder.build();
    match built {
        Ok(icon) => Some(icon),
        Err(error) => {
            log::warn!("the tray icon could not be read: {error}");
            None
        }
    }
}

/// An image-only status item takes its accessibility name from its image; the tooltip is only
/// help text, so without a description VoiceOver finds an unnamed button.
#[cfg(target_os = "macos")]
fn named(icon: Icon) -> gpui_tray::Result<Icon> {
    let image = icon.to_ns_image()?;
    image.setAccessibilityDescription(Some(&objc2_foundation::NSString::from_str(TITLE)));
    Ok(Icon::from_ns_image(image))
}

/// What the actions need to reach.
#[derive(Clone)]
pub struct Surfaces {
    pub controller: Entity<Controller>,
    pub flow_bar: Entity<FlowBar>,
    pub meetings: Entity<Meetings>,
    pub shell: Entity<Shell>,
}

/// Wires every action of the tray and the app menu to what it does.
///
/// The listeners live in the app until the process ends, so they hold the surfaces weakly: a
/// strong handle there outlives the entity map and fails the leak check at exit.
pub fn register_actions(cx: &mut App, surfaces: &Surfaces) {
    let flow_bar = surfaces.flow_bar.downgrade();
    cx.on_action(move |_: &ToggleDictation, cx| {
        hook::record_event("tray", "toggle-dictation");
        let _ = flow_bar.update(cx, |bar, cx| bar.toggle(cx));
    });
    let controller = surfaces.controller.downgrade();
    cx.on_action(move |_: &PasteLastTranscript, cx| {
        hook::record_event("tray", "paste-last");
        let _ = controller.update(cx, |controller, cx| {
            if let Err(reason) = controller.dispatch(AppEvent::PasteLast, cx) {
                log::warn!("paste last from the tray was refused: {reason}");
            }
        });
    });
    let meetings = surfaces.meetings.downgrade();
    cx.on_action(move |_: &RecordMeeting, cx| {
        hook::record_event("tray", "record-meeting");
        let _ = meetings.update(cx, |meetings, cx| meetings.toggle(cx));
    });
    cx.on_action(|_: &ShowHushpen, cx| {
        hook::record_event("tray", "show");
        main_window::show(cx);
    });
    let shell = surfaces.shell.downgrade();
    cx.on_action(move |_: &ShowSettings, cx| {
        hook::record_event("tray", "settings");
        open_view(&shell, View::Settings, cx);
    });
    let shell = surfaces.shell.downgrade();
    cx.on_action(move |_: &ShowAbout, cx| {
        hook::record_event("tray", "about");
        match shell.upgrade().and_then(|shell| shell.read(cx).about()) {
            Some(about) => crate::about::open_window(&about, cx),
            None => open_view(&shell, View::About, cx),
        }
    });
    cx.on_action(|_: &HideHushpen, cx| main_window::hide_app(cx));
    cx.on_action(|_: &QuitHushpen, cx| {
        hook::record_event("tray", "quit");
        cx.quit();
    });
}

fn open_view(shell: &WeakEntity<Shell>, view: View, cx: &mut App) {
    let _ = shell.update(cx, |shell, cx| shell.select(view, cx));
    main_window::show(cx);
}

/// Keeps the tray handle alive for the whole run. Dropping it removes the icon.
struct Held {
    _tray: Tray,
}

impl gpui_kit::Global for Held {}

/// Shows the tray icon. `None` when the platform refuses it; the app then runs with no tray and
/// the main window minimizes on close.
pub fn install(
    cx: &mut App,
    controller: &Entity<Controller>,
    meetings: &Entity<Meetings>,
) -> Option<Tray> {
    let appearance = cx.window_appearance();
    let mut builder = Tray::builder().tooltip(TITLE).menu({
        let (controller, meetings) = (controller.downgrade(), meetings.downgrade());
        move |cx| {
            let now = controller
                .upgrade()
                .zip(meetings.upgrade())
                .map(|(controller, meetings)| now(&controller, &meetings, cx));
            menu_items(now.unwrap_or_default())
        }
    });
    if let Some(title) = panel_title() {
        builder = builder.title(title);
    }
    if let Some(icon) = icon_for(appearance, cx) {
        builder = builder.icon(icon);
    }
    let tray = match builder.build(cx) {
        Ok(tray) => tray,
        Err(error) => {
            log::warn!("the tray icon could not be shown: {error}");
            return None;
        }
    };
    cx.set_global(Held {
        _tray: tray.clone(),
    });

    let last = Rc::new(Cell::new(now(controller, meetings, cx)));
    let refresh = {
        let live = tray.clone();
        let (controller, meetings) = (controller.downgrade(), meetings.downgrade());
        move |cx: &mut App| {
            let Some((controller, meetings)) = controller.upgrade().zip(meetings.upgrade()) else {
                return;
            };
            let now = now(&controller, &meetings, cx);
            if last.replace(now) != now
                && let Err(error) = live.refresh_menu(cx)
            {
                log::warn!("the tray menu could not be updated: {error}");
            }
        }
    };
    let changed = refresh.clone();
    cx.observe(controller, move |_, cx| changed(cx)).detach();
    cx.observe(meetings, move |_, cx| refresh(cx)).detach();
    Some(tray)
}

/// Swaps the Linux glyph when the panel goes from light to dark. The window reports the
/// system appearance. macOS tints the template glyph itself, so it needs no swap.
pub fn follow_appearance(cx: &mut App, window: AnyWindowHandle, tray: &Tray) {
    if hushpen_core::os::Os::current() == hushpen_core::os::Os::Mac {
        return;
    }
    let tray = tray.clone();
    let _ = window.update(cx, |_, window, _| {
        window
            .observe_window_appearance(move |window, cx| {
                if let Some(icon) = icon_for(window.appearance(), cx)
                    && let Err(error) = tray.set_icon(icon, cx)
                {
                    log::warn!("the tray icon could not be swapped: {error}");
                }
            })
            .detach();
    });
}
