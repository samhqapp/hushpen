//! The Window size choice of Settings: how large the main window is, in percent of its least
//! size. Text and controls keep their size; a larger window shows more of a page.

use crate::theme::space;
use gpui_kit::{App, Global, Pixels, Size, px, size};
use serde_json::Value;

/// The setting that keeps the choice.
pub const SETTING: &str = "window.size";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowSize {
    /// The design size.
    #[default]
    Auto,
    Small,
    Medium,
    Large,
}

impl Global for WindowSize {}

impl WindowSize {
    /// Every choice with its stored key and its label, in the order the row shows them.
    pub const ALL: [(Self, &'static str, &'static str); 4] = [
        (Self::Auto, "auto", "Auto"),
        (Self::Small, "110", "110%"),
        (Self::Medium, "125", "125%"),
        (Self::Large, "150", "150%"),
    ];

    /// The choice of a stored value. Anything else is Auto.
    pub fn stored(value: Option<&Value>) -> Self {
        let key = value.and_then(Value::as_str);
        Self::ALL
            .iter()
            .find(|(_, name, _)| Some(*name) == key)
            .map_or(Self::Auto, |(choice, ..)| *choice)
    }

    pub fn key(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(choice, ..)| *choice == self)
            .map_or("auto", |(_, key, _)| *key)
    }

    /// The choice the app runs with.
    pub fn now(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The size of the window where the screen has room for it.
    pub fn full(self) -> Size<Pixels> {
        let of = |percent: f32| LEAST.map(|side| side * (percent / 100.0));
        match self {
            Self::Auto => size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
            Self::Small => of(110.0),
            Self::Medium => of(125.0),
            Self::Large => of(150.0),
        }
    }

    /// The size on a screen with `screen` usable points: the full one, or what a smaller screen
    /// has room for.
    pub fn on(self, screen: Size<Pixels>) -> Size<Pixels> {
        let full = self.full();
        let fit = |full: Pixels, screen: Pixels, least: Pixels| {
            full.min(screen - px(SCREEN_MARGIN)).max(least).round()
        };
        size(
            fit(full.width, screen.width, LEAST.width),
            fit(full.height, screen.height, LEAST.height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn on(choice: WindowSize, width: f32, height: f32) -> (f32, f32) {
        let fit = choice.on(size(px(width), px(height)));
        (f32::from(fit.width), f32::from(fit.height))
    }

    #[test]
    fn each_choice_is_a_percentage_of_the_least_size() {
        let sizes = WindowSize::ALL.map(|(choice, ..)| on(choice, 2560.0, 1440.0));
        assert_eq!(
            sizes,
            [
                (1175.0, 750.0),
                (1034.0, 660.0),
                (1175.0, 750.0),
                (1410.0, 900.0)
            ]
        );
    }

    #[test]
    fn a_small_screen_makes_the_window_smaller_and_never_less_than_the_least() {
        let free = SCREEN_MARGIN;
        // What the menu bar and the Dock leave of two MacBook screens.
        assert_eq!(on(WindowSize::Auto, 1512.0, 875.0), (1175.0, 750.0));
        assert_eq!(on(WindowSize::Auto, 1280.0, 720.0), (1175.0, 720.0 - free));
        assert_eq!(on(WindowSize::Large, 1512.0, 875.0), (1410.0, 875.0 - free));
        for (choice, ..) in WindowSize::ALL {
            assert_eq!(on(choice, 800.0, 500.0), (940.0, 600.0), "{choice:?}");
        }
    }

    #[test]
    fn a_choice_survives_its_stored_form_and_an_unknown_one_is_auto() {
        for (choice, key, _) in WindowSize::ALL {
            assert_eq!(choice.key(), key);
            assert_eq!(WindowSize::stored(Some(&json!(key))), choice);
        }
        for odd in [Some(json!("200")), Some(json!(125)), None] {
            assert_eq!(WindowSize::stored(odd.as_ref()), WindowSize::Auto);
        }
    }
}
