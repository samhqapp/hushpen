//! Voice notes without any storage: whether a dictation is a note ([`intent`]) and what the
//! note holds ([`structure`]). Every app shares these rules.

pub mod intent;
pub mod structure;
pub mod when;

pub use intent::{Config, Decision, Kind, Sensitivity, classify};
pub use structure::{ActionItem, Draft, structure};

use crate::insert::method::is_terminal;

/// Programs that hold code, by file name and by bundle id. "Note that" and "to do" are words of
/// a comment there.
const CODE_EDITORS: &[&str] = &[
    "code.exe",
    "code - insiders.exe",
    "vscodium.exe",
    "cursor.exe",
    "windsurf.exe",
    "zed.exe",
    "devenv.exe",
    "sublime_text.exe",
    "notepad++.exe",
    "idea64.exe",
    "pycharm64.exe",
    "webstorm64.exe",
    "rider64.exe",
    "clion64.exe",
    "goland64.exe",
    "rustrover64.exe",
    "studio64.exe",
    "code",
    "codium",
    "cursor",
    "windsurf",
    "zed",
    "dev.zed.zed",
    "sublime_text",
    "com.microsoft.vscode",
    "com.vscodium",
    "com.apple.dt.xcode",
    "com.sublimetext.4",
    "com.google.android.studio",
];

/// Whether a dictation into this app may become a note. Terminals and code editors always get
/// their words. `classes` are the names the platform has for the app in front.
pub fn may_take(classes: &[String]) -> bool {
    !is_terminal(classes)
        && !classes.iter().any(|class| {
            let class = class.to_lowercase();
            CODE_EDITORS.contains(&class.as_str()) || class.starts_with("com.jetbrains.")
        })
}

#[cfg(test)]
mod tests {
    use super::may_take;

    #[test]
    fn terminals_and_code_editors_always_get_their_words() {
        let may = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            may_take(&names)
        };
        for taken in [
            &["WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS"][..],
            &["Code.exe", "Chrome_WidgetWin_1"],
            &["Cursor.exe"],
            &["com.apple.Terminal"],
            &["com.jetbrains.pycharm"],
            &["gnome-terminal-server", "Gnome-terminal"],
        ] {
            assert!(!may(taken), "{taken:?}");
        }
        for free in [
            &["chrome.exe", "Chrome_WidgetWin_1"][..],
            &["WINWORD.EXE", "OpusApp"],
            &["notepad.exe", "Notepad"],
            &[],
        ] {
            assert!(may(free), "{free:?}");
        }
    }
}
