//! The macOS menu bar: Hushpen (About, Settings, Hide, Quit), Edit (Undo, Cut, Copy, Paste,
//! Select All), Window (Close Window), and Help (Forum, email). Other systems have no menu bar, so
//! [`install`] does nothing there.

use crate::actions::{CloseWindow, HideHushpen, QuitHushpen, ShowAbout, ShowSettings};
use crate::main_window;
#[cfg(target_os = "macos")]
use gpui_kit::KeyBinding;
use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll, Undo};
use gpui_kit::{App, Menu, MenuItem, OsAction};

gpui_kit::actions!(hushpen, [AskOnForum, EmailSupport]);

pub fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Hushpen").items([
            MenuItem::action("About Hushpen", ShowAbout),
            MenuItem::separator(),
            MenuItem::action("Settings…", ShowSettings),
            MenuItem::separator(),
            MenuItem::action("Hide Hushpen", HideHushpen),
            MenuItem::separator(),
            MenuItem::action("Quit Hushpen", QuitHushpen),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("Window").items([MenuItem::action("Close Window", CloseWindow)]),
        Menu::new("Help").items([
            MenuItem::action("Ask on the forum", AskOnForum),
            MenuItem::action("Email support", EmailSupport),
        ]),
    ]
}

/// Cmd+W: closes the window in front the way its close button does. The main window (with
/// Settings inside it) hides to the menu bar, or minimizes with no tray; the About window
/// closes. The flow bar never closes from a key, so dictation keeps working.
pub fn close_window(cx: &mut App) {
    if crate::about::close_window_if_active(cx) {
        return;
    }
    let active = cx.active_window();
    if active.is_some() && active == main_window::handle(cx) {
        main_window::step_aside(cx);
    }
}

/// Puts the menus in the menu bar, with the keys that macOS users expect for them.
pub fn install(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        cx.bind_keys([
            KeyBinding::new("cmd-q", QuitHushpen, None),
            KeyBinding::new("cmd-,", ShowSettings, None),
            KeyBinding::new("cmd-h", HideHushpen, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
        ]);
        cx.on_action(|_: &CloseWindow, cx| close_window(cx));
        cx.on_action(|_: &AskOnForum, _| open_help_link(hushpen_core::links::FORUM_URL));
        cx.on_action(|_: &EmailSupport, _| open_help_link(hushpen_core::links::SUPPORT_URL));
        cx.set_menus(menus());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

#[cfg(target_os = "macos")]
fn open_help_link(url: &str) {
    if let Err(error) = hushpen_platform::permissions::open_url(url) {
        log::warn!("Could not open {url}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    use gpui_kit::AppContext as _;

    fn titles(menu: &Menu) -> Vec<String> {
        menu.items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_hushpen_menu_has_about_settings_hide_and_quit() {
        let menus = menus();
        assert_eq!(menus[0].name, "Hushpen");
        assert_eq!(
            titles(&menus[0]),
            ["About Hushpen", "Settings…", "Hide Hushpen", "Quit Hushpen"]
        );
    }

    #[test]
    fn the_window_menu_has_close_window() {
        let menus = menus();
        assert_eq!(menus[2].name, "Window");
        assert_eq!(titles(&menus[2]), ["Close Window"]);
    }

    #[test]
    fn the_help_menu_has_forum_and_email_actions() {
        let menus = menus();
        assert_eq!(menus[3].name, "Help");
        assert_eq!(titles(&menus[3]), ["Ask on the forum", "Email support"]);
    }

    #[cfg(target_os = "macos")]
    struct Blank;

    #[cfg(target_os = "macos")]
    impl gpui_kit::Render for Blank {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    #[cfg(target_os = "macos")]
    fn open(cx: &mut gpui_kit::TestAppContext) -> gpui_kit::AnyWindowHandle {
        cx.update(|cx| {
            gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, |_, cx| {
                cx.new(|_| Blank)
            })
            .expect("open test window")
            .0
        })
    }

    #[cfg(target_os = "macos")]
    #[gpui_kit::test]
    fn cmd_w_hides_the_main_window_and_keeps_the_app(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(install);
        let main = open(cx);
        let calls = cx.update(|cx| main_window::testkit::install_fake(cx, main, true));
        cx.update_window(main, |_, window, _| window.activate_window())
            .unwrap();
        cx.simulate_keystrokes(main, "cmd-w");
        cx.run_until_parked();
        assert_eq!(calls.hidden.get(), 1);
        assert_eq!(
            cx.update(|cx| main_window::away(cx)),
            Some(main_window::Away::Hidden)
        );
        assert!(cx.update(|cx| cx.windows().contains(&main)), "only hidden");
    }

    #[cfg(target_os = "macos")]
    #[gpui_kit::test]
    fn cmd_w_in_the_main_window_hides_it_when_appkit_calls_another_window_main(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        cx.update(crate::theme::install);
        cx.update(install);
        let main = cx.update(|cx| {
            gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| crate::shell::Shell::new(window, cx))
            })
            .unwrap()
            .0
        });
        let calls = cx.update(|cx| main_window::testkit::install_fake(cx, main, true));
        // The app's "main window" is another window while the keys go to the main one.
        let other = open(cx);
        cx.update_window(other, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        cx.simulate_keystrokes(main, "cmd-w");
        cx.run_until_parked();
        assert_eq!(calls.hidden.get(), 1);
    }

    #[cfg(target_os = "macos")]
    #[gpui_kit::test]
    fn cmd_w_in_another_window_leaves_the_main_window_alone(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(install);
        let main = open(cx);
        let calls = cx.update(|cx| main_window::testkit::install_fake(cx, main, true));
        let other = open(cx);
        cx.update_window(other, |_, window, _| window.activate_window())
            .unwrap();
        cx.simulate_keystrokes(other, "cmd-w");
        cx.run_until_parked();
        assert_eq!(calls.hidden.get(), 0);
        assert_eq!(cx.update(|cx| main_window::away(cx)), None);
    }

    #[test]
    fn the_edit_menu_has_the_five_text_commands() {
        let menus = menus();
        assert_eq!(menus[1].name, "Edit");
        assert_eq!(
            titles(&menus[1]),
            ["Undo", "Cut", "Copy", "Paste", "Select All"]
        );
    }
}
