//! How the main window is created: its fixed size and, per platform, who draws the title bar.
//!
//! macOS keeps the system's traffic lights on a transparent title bar over a transparent window.
//! The native sidebar material sits behind the sidebar column (see `add_sidebar_material`), so the
//! sidebar shows a blur of what is behind the window. GPUI's own blurred background shows no blur
//! on current macOS. Linux has no system chrome to keep: the window is frameless and the app
//! draws close and minimize itself (see `window_controls`). With a compositor the Linux window is
//! transparent too, with rounded corners, a translucent sidebar, and the KDE blur property (see
//! `apply_look`). Without one it stays opaque and square, because a transparent
//! window on a bare X server renders black. The Windows window is always opaque: the app draws
//! the same buttons, and the system draws the round corners, the border, and the shadow.

use crate::native::native_handle;
use crate::theme::{self, chrome, size as sizes, space};
use gpui_kit::base::Root;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Decorations, Entity, Global, Hsla, Pixels, PlatformDisplay,
    Point, Rgba, Size, Styled as _, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, point, px, size, transparent_black,
};
use hushpen_platform::window::{Frame, SizeLimits};
use std::rc::Rc;
use std::time::Duration;

/// How often the app reads whether a compositor runs. One selection-owner query, so cheap.
const COMPOSITOR_POLL: Duration = Duration::from_secs(1);

/// How often, and how many times, a Wayland window looks for the screen it opened on.
const SCREEN_POLL: Duration = Duration::from_millis(50);
const SCREEN_POLLS: usize = 40;

/// What a screen smaller than the window keeps free on each axis, both sides together, so the
/// window does not touch the menu bar and the Dock. Linux does not say what its panels take, so
/// there it is the height of a panel more.
const SCREEN_MARGIN: f32 = if cfg!(target_os = "linux") {
    64.0
} else {
    24.0
};

/// The least the window is on any screen: the size every page still fits in.
pub(crate) const LEAST: Size<Pixels> = Size {
    width: px(940.0),
    height: px(600.0),
};

/// The one size the window has on a screen with `screen` usable points: the design size, or what
/// a smaller screen has room for.
pub fn window_size(screen: Size<Pixels>) -> Size<Pixels> {
    let fit = |design: f32, screen: Pixels, least: Pixels| {
        px(design)
            .min(screen - px(SCREEN_MARGIN))
            .max(least)
            .floor()
    };
    size(
        fit(space::WINDOW_WIDTH, screen.width, LEAST.width),
        fit(space::WINDOW_HEIGHT, screen.height, LEAST.height),
    )
}

/// The limits that hold the native window at `window`.
/// `frame` is what a client-decorated window adds on both sides (see `frame`). `scale` turns
/// points into the units the platform reads: X11 size hints are device pixels, while AppKit
/// takes points and Win32 scales by the window's DPI itself, so those pass 1.
pub fn size_limits(window: Size<Pixels>, frame: f32, scale: f32) -> SizeLimits {
    let units = |points: Pixels| ((f32::from(points) + frame) * scale).round() as u16;
    let height = units(window.height);
    SizeLimits {
        width: units(window.width),
        min_height: height,
        max_height: height,
    }
}

/// What the Kit root takes from the width and the height of a client-decorated Linux window: its
/// 20 point shadow margin on each side (`gpui-component` `SHADOW_SIZE`). The window opens that
/// much larger, so the visible window keeps its design size.
pub const CLIENT_FRAME: f32 = if cfg!(target_os = "linux") { 40.0 } else { 0.0 };

/// The frame the window has now: `CLIENT_FRAME` while the app draws the decorations, else none.
pub fn frame(window: &Window) -> f32 {
    match window.window_decorations() {
        Decorations::Client { .. } => CLIENT_FRAME,
        Decorations::Server => 0.0,
    }
}

/// The margin on both sides of a page. At the least size the window ever has it is the margin
/// that size was drawn for, so a small screen gives its room to the content.
pub fn page_margin(window: &Window) -> Pixels {
    margin_at(window.viewport_size().width - px(frame(window)))
}

fn margin_at(window: Pixels) -> Pixels {
    let (least, design) = (f32::from(LEAST.width), space::WINDOW_WIDTH);
    let room = ((f32::from(window) - least) / (design - least)).clamp(0.0, 1.0);
    px((space::XXL + (space::PAGE_MARGIN - space::XXL) * room).floor())
}

/// The width of a page between its margins.
pub fn page_width(window: &Window) -> Pixels {
    window.viewport_size().width
        - px(frame(window) + space::SIDEBAR_WIDTH)
        - page_margin(window) * 2.0
}

/// The window size for `display`. With no screen known, the window has its design size.
fn size_on(display: Option<Rc<dyn PlatformDisplay>>) -> Size<Pixels> {
    display.map_or(
        size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
        |display| window_size(display.visible_bounds().size),
    )
}

/// The size the window opens with. X11 calls the whole desktop one screen, and the window keeps
/// this size there, so it has to fit the smallest monitor.
fn opened_size(cx: &App) -> Size<Pixels> {
    let display = cx.primary_display();
    #[cfg(target_os = "linux")]
    if !on_wayland()
        && let Some(display) = &display
        && let Some(least) = hushpen_platform::window::least_screen()
    {
        let points = f32::from(display.bounds().size.width) / least.desktop_width;
        return window_size(size(px(least.width * points), px(least.height * points)));
    }
    size_on(display)
}

/// Whether this is a Wayland session. It names the screen only once the window is on it, holds
/// no size, and counts the Kit root's margin in the opened size.
fn on_wayland() -> bool {
    #[cfg(target_os = "linux")]
    return hushpen_platform::keys::session::detect()
        == hushpen_platform::keys::session::Session::Wayland;
    #[cfg(not(target_os = "linux"))]
    false
}

/// The options for the main window. The caller adds the app id.
pub fn main_window_options(cx: &App) -> WindowOptions {
    let window = opened_size(cx);
    let see_through = chrome::sidebar(cx).see_through();
    // Wayland takes the opened size as the whole surface, so the Kit root's margin must be added
    // to it. X11 takes it as the visible window and adds the margin itself.
    let frame = if see_through && on_wayland() {
        CLIENT_FRAME
    } else {
        0.0
    };
    let opened = size(window.width + px(frame), window.height + px(frame));
    WindowOptions {
        // `hold_size` holds the exact size. This only lets a smaller screen have a smaller one.
        window_min_size: Some(LEAST),
        ..options(
            Bounds::centered(None, opened, cx),
            matches!(hushpen_core::os::Os::current(), hushpen_core::os::Os::Mac),
            see_through,
        )
    }
}

/// The size the window was last given, so it changes only when it has to.
struct Fitted {
    size: Size<Pixels>,
    /// A size that was already corrected once. A tiling compositor can insist on its own size,
    /// and asking again and again would never end.
    corrected: Option<Size<Pixels>>,
}

impl Fitted {
    fn new(size: Size<Pixels>) -> Self {
        Self {
            size,
            corrected: None,
        }
    }

    /// Whether the window must be resized to `next`, the size its screen has room for. `now` is
    /// the size it has, on a system that lets a person drag it to another one.
    fn needs(&mut self, next: Size<Pixels>, now: Option<Size<Pixels>>) -> bool {
        let moved = next != self.size;
        if moved {
            *self = Self::new(next);
        }
        let Some(now) = now else {
            return moved;
        };
        let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 1.0;
        if (near(now.width, next.width) && near(now.height, next.height))
            || self.corrected == Some(now)
        {
            return false;
        }
        self.corrected = Some(now);
        true
    }
}

/// Keeps the size alive: the window bounds observer ends when its entity is dropped.
struct Kept(#[expect(dead_code, reason = "held only to keep the entity alive")] Entity<Fitted>);

impl Global for Kept {}

/// Holds the main window at the size it opened with, and gives it a new one when it moves to a
/// screen with less or more room.
pub fn hold_size(window: &mut Window, cx: &mut App) {
    let opened = opened_size(cx);
    lock(window, opened);
    let wayland = on_wayland();
    let fitted = cx.new(|_| Fitted::new(opened));
    fitted.update(cx, |_, cx| {
        cx.observe_window_bounds(window, move |fitted: &mut Fitted, window, cx| {
            // The blur follows the sidebar, which is as tall as the window.
            #[cfg(target_os = "linux")]
            apply_look(window, cx);
            // X11 keeps the size the window opened with: the thread that guards its size hints
            // holds the first limits.
            if wayland || !cfg!(target_os = "linux") {
                fit(fitted, wayland, window, cx);
            }
        })
        .detach();
        if wayland {
            // The screen is known a moment after the window shows, and nothing announces it.
            cx.spawn_in(window, async move |fitted, cx| {
                for _ in 0..SCREEN_POLLS {
                    cx.background_executor().timer(SCREEN_POLL).await;
                    let known = fitted.update_in(cx, |fitted, window, cx| {
                        let known = window.display(cx).is_some();
                        if known {
                            fit(fitted, wayland, window, cx);
                        }
                        known
                    });
                    if known.unwrap_or(true) {
                        break;
                    }
                }
            })
            .detach();
        }
    });
    cx.set_global(Kept(fitted));
}

/// Gives the window the size its screen has room for, when it has another one.
fn fit(fitted: &mut Fitted, wayland: bool, window: &mut Window, cx: &mut App) {
    let next = size_on(window.display(cx));
    if !wayland {
        if fitted.needs(next, None) {
            lock(window, next);
            window.resize(next);
        }
        return;
    }
    // A window tiled to an edge has the size the person asked the compositor for.
    if let Decorations::Client { tiling } = window.window_decorations()
        && tiling.is_tiled()
    {
        return;
    }
    let margin = px(frame(window));
    let whole = window.viewport_size();
    let now = size(whole.width - margin, whole.height - margin);
    if fitted.needs(next, Some(now)) {
        // Not inside the resize that is being reported now: GPUI would miss the second one.
        window.on_next_frame(move |window, _| {
            window.resize(size(next.width + margin, next.height + margin));
        });
    }
}

fn lock(window: &Window, content: Size<Pixels>) {
    // Only X11 reads the limits in device pixels (see `size_limits`).
    let scale = if cfg!(target_os = "linux") {
        window.scale_factor()
    } else {
        1.0
    };
    let limits = size_limits(content, frame(window), scale);
    if let Err(error) = hushpen_platform::window::lock_chrome(native_handle(window), limits) {
        log::warn!("could not lock the window chrome: {error}");
    }
}

fn options(bounds: Bounds<Pixels>, native_chrome: bool, see_through: bool) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // Linux and Windows get a window title, so window lists and tools that look for the app's
        // window by name (such as the AppImage catalog test) find "Hushpen". macOS shows none.
        titlebar: Some(TitlebarOptions {
            title: (!native_chrome).then(|| "Hushpen".into()),
            appears_transparent: true,
            // The real button frame is read once the window is open (see `app.rs`).
            traffic_light_position: native_chrome
                .then(|| traffic_light_position(sizes::TRAFFIC_LIGHT)),
        }),
        window_background: background(see_through),
        // GPUI asks Wayland for server decorations unless told otherwise, which adds the desktop
        // title bar above the one the app draws. macOS ignores it.
        window_decorations: Some(WindowDecorations::Client),
        // The native limits (see `size_limits`) hold the size. On macOS a window that cannot
        // resize also shows no resize cursor at its edges. Windows draws the round corners and
        // the shadow only on a window with the resize frame.
        is_resizable: !native_chrome,
        is_minimizable: true,
        ..Default::default()
    }
}

/// Where AppKit draws the traffic lights, for a standard button frame `button_height` high.
/// GPUI puts the origin of the button frame here, and the frame is taller than the circle it
/// centers, so the top follows from the frame: its center lands on the chrome center line.
pub fn traffic_light_position(button_height: f32) -> Point<gpui_kit::Pixels> {
    point(
        px(sizes::TRAFFIC_LIGHT_INSET),
        px(theme::chrome_top(button_height)),
    )
}

fn background(see_through: bool) -> WindowBackgroundAppearance {
    if see_through {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// What `hookctl state` reports for the window background.
pub fn background_name(see_through: bool) -> &'static str {
    match background(see_through) {
        WindowBackgroundAppearance::Transparent => "transparent",
        WindowBackgroundAppearance::Blurred => "blurred",
        _ => "opaque",
    }
}

/// What `hookctl state` reports for the sidebar fill: a color (with its alpha when the fill is
/// translucent), or `none` when the sidebar shows the native sidebar material.
pub fn sidebar_fill_name(look: chrome::Sidebar, dark: bool) -> String {
    match look.fill(dark) {
        Some(fill) => {
            let Rgba { r, g, b, a } = fill;
            let byte = |channel: f32| (channel * 255.0).round() as u8;
            if a >= 1.0 {
                format!("#{:02X}{:02X}{:02X}", byte(r), byte(g), byte(b))
            } else {
                format!(
                    "#{:02X}{:02X}{:02X}{:02X}",
                    byte(r),
                    byte(g),
                    byte(b),
                    byte(a)
                )
            }
        }
        None => "none".to_owned(),
    }
}

/// What the Kit root paints under the whole window: `fill`, or the theme background with
/// `None` (its default). A see-through window paints nothing there, so what is behind the
/// window shows where no view paints. A window without a Kit root is left alone.
pub fn set_root_fill(fill: Option<Hsla>, window: &mut Window, cx: &mut App) {
    let Some(root) = window.root::<Root>().flatten() else {
        return;
    };
    root.update(cx, |root, cx| {
        root.style().background = fill.map(Into::into);
        cx.notify();
    });
}

/// The see-through parts that live outside the views: the window background and the root fill.
/// Called when the window opens and when a compositor comes or goes.
pub fn apply_see_through(see_through: bool, window: &mut Window, cx: &mut App) {
    window.set_background_appearance(background(see_through));
    set_root_fill(see_through.then(transparent_black), window, cx);
}

/// The whole see-through look for the current compositor reading: the window background, the
/// root fill, and on Linux the blur behind the sidebar. Called when the window opens and when
/// a compositor comes or goes.
pub fn apply_look(window: &mut Window, cx: &mut App) {
    let look = chrome::sidebar(cx);
    apply_see_through(look.see_through(), window, cx);
    let handle = native_handle(window);
    let blur = if look == chrome::Sidebar::Blurred {
        let scale = window.scale_factor();
        let device = |length: f32| (length * scale).round() as u32;
        // The sidebar sits inside the margin the Kit root keeps around a client-decorated window.
        let margin = frame(window) / 2.0;
        let sidebar = Frame {
            x: device(margin) as i32,
            y: device(margin) as i32,
            width: device(space::SIDEBAR_WIDTH),
            height: device(f32::from(window.viewport_size().height) - 2.0 * margin),
        };
        hushpen_platform::window::blur_behind(handle, sidebar)
    } else {
        hushpen_platform::window::clear_blur_behind(handle)
    };
    if let Err(error) = blur {
        log::warn!("could not set the sidebar blur: {error}");
    }
}

/// Follows a compositor that starts or stops while the app runs, with one read a second, and
/// repaints the main window in its new look. Only Linux can lose its compositor.
pub fn follow_compositor(cx: &mut App) {
    if hushpen_core::os::Os::current() != hushpen_core::os::Os::Linux {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(COMPOSITOR_POLL).await;
            let running = hushpen_platform::window::compositor_running();
            cx.update(|cx| {
                if chrome::set_compositor(running, cx)
                    && let Some(main) = crate::main_window::handle(cx)
                {
                    let _ = main.update(cx, |_, window, cx| apply_look(window, cx));
                }
            });
        }
    })
    .detach();
}

/// The fill the Kit root paints under the whole window: its own fill, else the theme
/// background. `None` when it paints nothing.
pub fn root_fill(window: &Window, cx: &mut App) -> Option<Hsla> {
    let own = window
        .root::<Root>()
        .flatten()
        .and_then(|root| root.update(cx, |root, _| root.style().background.clone()));
    let color = match own {
        Some(fill) => fill.color().and_then(|background| background.as_solid()),
        None => Some(cx.theme().background),
    };
    color.filter(|color| !color.is_transparent())
}

/// What `hookctl state` reports for the root fill: a color, or `none` when the root paints
/// nothing and the window background shows.
pub fn root_fill_name(window: &Window, cx: &mut App) -> String {
    match root_fill(window, cx) {
        Some(color) => {
            let Rgba { r, g, b, .. } = color.into();
            let byte = |channel: f32| (channel * 255.0).round() as u8;
            format!("#{:02X}{:02X}{:02X}", byte(r), byte(g), byte(b))
        }
        None => "none".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;

    fn bounds() -> Bounds<gpui_kit::Pixels> {
        Bounds {
            origin: Point::default(),
            size: size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
        }
    }

    #[test]
    fn the_window_opens_at_its_design_size_and_does_not_resize() {
        let options = options(bounds(), true, true);
        assert_eq!((space::WINDOW_WIDTH, space::WINDOW_HEIGHT), (1410.0, 900.0));
        assert!(!options.is_resizable);
        assert!(options.is_minimizable);
        assert_eq!(
            options.window_bounds,
            Some(WindowBounds::Windowed(bounds()))
        );
    }

    #[test]
    fn a_small_screen_makes_the_window_smaller_and_never_less_than_the_least() {
        let on = |width: f32, height: f32| {
            let fit = window_size(size(px(width), px(height)));
            (f32::from(fit.width), f32::from(fit.height))
        };
        let free = SCREEN_MARGIN;
        assert_eq!(on(1920.0, 1080.0), (1410.0, 900.0));
        // What the menu bar and the Dock leave of two MacBook screens.
        assert_eq!(
            on(1512.0, 875.0),
            (1410.0, 875.0 - free),
            "1512 x 982 points"
        );
        assert_eq!(
            on(1440.0, 806.0),
            (f32::min(1410.0, 1440.0 - free), 806.0 - free),
            "1440 x 900 points"
        );
        assert_eq!(on(1280.0, 720.0), (1280.0 - free, 720.0 - free));
        assert_eq!(on(800.0, 500.0), (940.0, 600.0), "every page still fits");
    }

    #[test]
    fn a_smaller_window_gives_its_margin_to_the_page() {
        assert_eq!(margin_at(px(space::WINDOW_WIDTH)), px(space::PAGE_MARGIN));
        assert_eq!(margin_at(LEAST.width), px(space::XXL));
        assert_eq!(margin_at(px(1175.0)), px(37.0), "half way");
        assert_eq!(margin_at(px(500.0)), px(space::XXL));
        assert_eq!(margin_at(px(2000.0)), px(space::PAGE_MARGIN));
    }

    #[test]
    fn the_window_is_resized_only_when_its_screen_or_a_drag_asks_for_it() {
        let of = |width: f32, height: f32| size(px(width), px(height));
        let (design, small) = (of(1410.0, 900.0), of(1256.0, 696.0));
        // macOS and Windows hold the size themselves, so only another screen counts.
        let mut held = Fitted::new(design);
        assert!(!held.needs(design, None));
        assert!(held.needs(small, None), "a smaller screen");
        assert!(!held.needs(small, None), "once");
        assert!(held.needs(design, None), "and back");
        // Wayland lets a person drag the edge.
        let mut dragged = Fitted::new(design);
        assert!(!dragged.needs(design, Some(design)));
        assert!(dragged.needs(design, Some(of(1480.0, 900.0))));
        assert!(!dragged.needs(design, Some(design)), "it is back");
        assert!(dragged.needs(small, Some(design)), "a smaller screen");
        // A compositor that insists on its own size is asked once.
        let tile = of(960.0, 1040.0);
        assert!(dragged.needs(small, Some(tile)));
        assert!(!dragged.needs(small, Some(tile)));
    }

    #[test]
    fn the_native_limits_hold_one_size() {
        let window = bounds().size;
        let held = |frame, scale| {
            let limits = size_limits(window, frame, scale);
            assert_eq!(limits.min_height, limits.max_height);
            (limits.width, limits.max_height)
        };
        assert_eq!(held(0.0, 1.0), (1410, 900));
        assert_eq!(held(40.0, 1.0), (1450, 940));
        // An X11 screen at scale 2 reads the hints in device pixels: the window stays 1410 points.
        assert_eq!(held(40.0, 2.0), (2900, 1880));
    }

    #[test]
    fn macos_asks_for_a_transparent_title_bar_with_the_lights_at_20_20() {
        let options = options(bounds(), true, true);
        let titlebar = options.titlebar.expect("a native title bar on macOS");
        assert!(titlebar.appears_transparent);
        assert_eq!(
            titlebar.traffic_light_position,
            Some(point(px(20.0), px(20.0)))
        );
    }

    /// AppKit's close button frame is taller than its 12 px circle (14 to 16 px before macOS
    /// 26, more after), and GPUI places the frame, so the lights move up by half the extra.
    #[test]
    fn the_native_lights_center_on_the_chrome_line_for_any_button_frame() {
        for height in [12.0, 14.0, 16.0, 22.0] {
            let origin = traffic_light_position(height);
            let center = f32::from(origin.y) + height / 2.0;
            assert_eq!(f32::from(origin.x), sizes::TRAFFIC_LIGHT_INSET, "{height}");
            assert!(
                (center - sizes::CHROME_CENTER).abs() <= 0.5,
                "a {height} px frame centers at {center}"
            );
        }
        assert_eq!(f32::from(traffic_light_position(14.0).y), 19.0);
    }

    #[test]
    fn macos_makes_the_window_transparent_so_the_sidebar_material_shows() {
        assert_eq!(
            options(bounds(), true, true).window_background,
            WindowBackgroundAppearance::Transparent
        );
    }

    #[test]
    fn linux_is_frameless_and_opaque_without_a_compositor() {
        let options = options(bounds(), false, false);
        assert_eq!(options.window_decorations, Some(WindowDecorations::Client));
        assert_eq!(
            options.window_background,
            WindowBackgroundAppearance::Opaque
        );
    }

    /// With a compositor the Linux window gets the ARGB visual and what is behind it shows
    /// through; without one a transparent window would render black, so it stays opaque.
    #[test]
    fn linux_with_a_compositor_is_frameless_and_transparent() {
        let options = options(bounds(), false, true);
        assert_eq!(
            options.window_background,
            WindowBackgroundAppearance::Transparent
        );
    }

    #[test]
    fn linux_and_windows_name_the_window_and_have_no_traffic_lights() {
        let titlebar = options(bounds(), false, true)
            .titlebar
            .expect("a title for the window list");
        assert_eq!(titlebar.title.as_deref(), Some("Hushpen"));
        assert_eq!(titlebar.traffic_light_position, None);
        let mac = options(bounds(), true, true).titlebar.unwrap();
        assert_eq!(mac.title, None);
    }

    #[test]
    fn the_hook_names_follow_the_sidebar_look() {
        assert_eq!(background_name(true), "transparent");
        assert_eq!(background_name(false), "opaque");
        assert_eq!(sidebar_fill_name(chrome::Sidebar::Native, true), "none");
        assert_eq!(sidebar_fill_name(chrome::Sidebar::Native, false), "none");
        assert_eq!(sidebar_fill_name(chrome::Sidebar::Solid, true), "#2B2B2D");
        assert_eq!(sidebar_fill_name(chrome::Sidebar::Solid, false), "#E8E8EA");
        assert_eq!(
            sidebar_fill_name(chrome::Sidebar::Blurred, true),
            "#2B2B2DCC"
        );
        assert_eq!(
            sidebar_fill_name(chrome::Sidebar::Blurred, false),
            "#E8E8EACC"
        );
    }

    fn open_shell(cx: &mut gpui_kit::TestAppContext) -> gpui_kit::AnyWindowHandle {
        cx.update(gpui_kit::init);
        cx.update(crate::theme::install);
        let (handle, _) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds())),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| crate::shell::Shell::new(window, cx)),
                )
            })
            .expect("open test window");
        handle
    }

    fn root_fill_of(
        cx: &mut gpui_kit::TestAppContext,
        handle: gpui_kit::AnyWindowHandle,
        translucent: bool,
    ) -> Option<Hsla> {
        cx.update_window(handle, |_, window, cx| {
            if let Some(root) = window.root::<Root>().flatten() {
                root.update(cx, |root, _| root.style().background = None);
            }
            set_root_fill(translucent.then(transparent_black), window, cx);
            window.render_frame(cx);
            root_fill(window, cx)
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn a_translucent_window_root_paints_no_fill(cx: &mut gpui_kit::TestAppContext) {
        let handle = open_shell(cx);
        assert_eq!(root_fill_of(cx, handle, true), None);
        let name = cx
            .update_window(handle, |_, window, cx| root_fill_name(window, cx))
            .unwrap();
        assert_eq!(name, "none");
    }

    #[gpui_kit::test]
    fn a_solid_window_root_keeps_the_content_color(cx: &mut gpui_kit::TestAppContext) {
        let handle = open_shell(cx);
        let content = cx.update(|cx| crate::theme::palette(cx).content);
        assert_eq!(root_fill_of(cx, handle, false), Some(content.into()));
    }

    #[gpui_kit::test]
    fn the_main_window_root_matches_the_platform(cx: &mut gpui_kit::TestAppContext) {
        let handle = open_shell(cx);
        cx.run_until_parked();
        let fill = cx
            .update_window(handle, |_, window, cx| root_fill(window, cx))
            .unwrap();
        let content = cx.update(|cx| crate::theme::palette(cx).content);
        let see_through = cx.update(|cx| chrome::sidebar(cx).see_through());
        if see_through {
            assert_eq!(fill, None);
        } else {
            assert_eq!(fill, Some(content.into()));
        }
    }
}
