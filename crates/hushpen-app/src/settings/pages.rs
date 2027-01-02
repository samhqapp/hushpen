//! Where every setting lives: the pages of Settings, the two views that open from it, and the
//! cards of rows on each of them (D-26).

use super::search::{ROWS, RowId};
use crate::views::View;
use hushpen_core::os::Os;

/// The pages of Settings. It always opens on General, which has the settings people change most
/// and the way to every other page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Shortcuts,
    Sound,
    Dictation,
    Cleanup,
    ReadAloud,
    Calls,
    Permissions,
    App,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 9] = [
        SettingsPage::General,
        SettingsPage::Shortcuts,
        SettingsPage::Sound,
        SettingsPage::Dictation,
        SettingsPage::Cleanup,
        SettingsPage::ReadAloud,
        SettingsPage::Calls,
        SettingsPage::Permissions,
        SettingsPage::App,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SettingsPage::General => "General",
            SettingsPage::Shortcuts => "Shortcuts",
            SettingsPage::Sound => "Microphone & sounds",
            SettingsPage::Dictation => "Dictation",
            SettingsPage::Cleanup => "Cleanup",
            SettingsPage::ReadAloud => "Read aloud",
            SettingsPage::Calls => "Calls & privacy",
            SettingsPage::Permissions => "Permissions",
            SettingsPage::App => "App & updates",
        }
    }

    /// The few words beside the title that say what the page is for.
    pub fn subtitle(self) -> &'static str {
        match self {
            SettingsPage::General => "What people change most",
            SettingsPage::Shortcuts => "The keys that start things",
            SettingsPage::Sound => "What goes in, and what you hear",
            SettingsPage::Dictation => "While you talk",
            SettingsPage::Cleanup => "How your words become clean text",
            SettingsPage::ReadAloud => "Selected text, spoken",
            SettingsPage::Calls => "Call recording and your data",
            SettingsPage::Permissions if Os::current() == Os::Mac => "What macOS lets Hushpen do",
            SettingsPage::Permissions => "What your system lets Hushpen do",
            SettingsPage::App => "Start, window and new versions",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            SettingsPage::General => "general",
            SettingsPage::Shortcuts => "shortcuts",
            SettingsPage::Sound => "sound",
            SettingsPage::Dictation => "dictation",
            SettingsPage::Cleanup => "cleanup",
            SettingsPage::ReadAloud => "readAloud",
            SettingsPage::Calls => "calls",
            SettingsPage::Permissions => "permissions",
            SettingsPage::App => "app",
        }
    }

    /// The page of a key. The pages that were named Audio and Advanced still open by those keys.
    pub fn from_key(key: &str) -> Option<SettingsPage> {
        match key {
            "audio" => Some(SettingsPage::Sound),
            "advanced" => Some(SettingsPage::App),
            _ => Self::ALL.into_iter().find(|page| page.key() == key),
        }
    }
}

/// A place General leads to: a page of Settings, or a view of its own that opens from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Page(SettingsPage),
    View(View),
}

impl Place {
    /// The two cards under All other settings on General.
    pub const LISTS: [[Place; 5]; 2] = [
        [
            Place::Page(SettingsPage::Shortcuts),
            Place::Page(SettingsPage::Sound),
            Place::Page(SettingsPage::Dictation),
            Place::Page(SettingsPage::Cleanup),
            Place::View(View::Models),
        ],
        [
            Place::View(View::Devices),
            Place::Page(SettingsPage::ReadAloud),
            Place::Page(SettingsPage::Calls),
            Place::Page(SettingsPage::Permissions),
            Place::Page(SettingsPage::App),
        ],
    ];

    pub fn title(self) -> &'static str {
        match self {
            Place::Page(page) => page.title(),
            Place::View(view) => view.title(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Place::Page(page) => page.key(),
            Place::View(view) => view.key(),
        }
    }

    /// The names of what is there, for the line under the title in the list.
    pub(super) fn holds(self) -> String {
        match self {
            Place::View(View::Devices) => "Where AI cleanup runs, your devices".to_owned(),
            Place::Page(SettingsPage::Permissions) => {
                "Microphone, keyboard, other access".to_owned()
            }
            _ => ROWS
                .iter()
                .filter(|meta| meta.id.place() == self && meta.shows())
                .map(|meta| meta.label)
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// The cards of rows, page by page. Each has a title above its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Dictate,
    SelectedText,
    Microphone,
    Sounds,
    Speech,
    Bar,
    Text,
    AiCleanup,
    Profile,
    Models,
    Devices,
    Agents,
    Voice,
    Calls,
    YourData,
    Start,
    Window,
    Updates,
    About,
}

impl Section {
    pub const ALL: [Section; 19] = [
        Section::Dictate,
        Section::SelectedText,
        Section::Microphone,
        Section::Sounds,
        Section::Speech,
        Section::Bar,
        Section::Text,
        Section::AiCleanup,
        Section::Profile,
        Section::Models,
        Section::Devices,
        Section::Agents,
        Section::Voice,
        Section::Calls,
        Section::YourData,
        Section::Start,
        Section::Window,
        Section::Updates,
        Section::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Dictate => "Dictate",
            Section::SelectedText => "Selected text",
            Section::Microphone => "Microphone",
            Section::Sounds => "Sounds",
            Section::Speech => "Speech",
            Section::Bar => "Dictation bar",
            Section::Text => "Text",
            Section::AiCleanup | Section::Devices => "AI cleanup",
            Section::Profile => "Profile",
            Section::Models => "Models on this computer",
            Section::Agents => "Agents",
            Section::Voice => "Voice",
            Section::Calls => "Calls",
            Section::YourData => "Your data",
            Section::Start => "Start",
            Section::Window => "Window",
            Section::Updates => "Updates",
            Section::About => "About",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Section::Dictate => "dictate",
            Section::SelectedText => "selectedText",
            Section::Microphone => "microphone",
            Section::Sounds => "sounds",
            Section::Speech => "speech",
            Section::Bar => "flowbar",
            Section::Text => "text",
            Section::AiCleanup => "cleanup",
            Section::Profile => "profile",
            Section::Models => "models",
            Section::Devices => "devices",
            Section::Agents => "agents",
            Section::Voice => "readAloud",
            Section::Calls => "calls",
            Section::YourData => "data",
            Section::Start => "start",
            Section::Window => "window",
            Section::Updates => "updates",
            Section::About => "about",
        }
    }

    /// Other names a search finds the whole card by: the ones it had before too.
    pub(super) fn also(self) -> &'static str {
        match self {
            Section::Dictate | Section::SelectedText => "shortcuts",
            Section::Microphone | Section::Sounds => "audio",
            Section::Speech => "recording",
            Section::Bar => "flow bar",
            Section::Text | Section::Profile | Section::Devices => "cleanup",
            Section::Models => "speech engine",
            Section::Voice => "read aloud",
            Section::Calls => "recording",
            Section::YourData => "privacy storage",
            Section::Start | Section::Window => "general",
            Section::AiCleanup | Section::Agents | Section::Updates | Section::About => "",
        }
    }

    pub fn place(self) -> Place {
        match self {
            Section::Dictate | Section::SelectedText => Place::Page(SettingsPage::Shortcuts),
            Section::Microphone | Section::Sounds => Place::Page(SettingsPage::Sound),
            Section::Speech | Section::Bar => Place::Page(SettingsPage::Dictation),
            Section::Text | Section::AiCleanup | Section::Profile => {
                Place::Page(SettingsPage::Cleanup)
            }
            Section::Models => Place::View(View::Models),
            Section::Devices => Place::View(View::Devices),
            // Its switch stands in the list on General.
            Section::Agents => Place::Page(SettingsPage::General),
            Section::Voice => Place::Page(SettingsPage::ReadAloud),
            Section::Calls | Section::YourData => Place::Page(SettingsPage::Calls),
            Section::Start | Section::Window | Section::Updates | Section::About => {
                Place::Page(SettingsPage::App)
            }
        }
    }
}

impl RowId {
    /// Where the row lives. General repeats some rows; that is never their home.
    pub(super) fn place(self) -> Place {
        let meta = ROWS.iter().find(|meta| meta.id == self);
        meta.map_or(Place::Page(SettingsPage::General), |meta| {
            meta.section.place()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_and_every_page_has_a_way_in_from_general() {
        let listed: Vec<Place> = Place::LISTS.into_iter().flatten().collect();
        for meta in ROWS.iter().filter(|meta| meta.id != RowId::Agents) {
            assert!(listed.contains(&meta.id.place()), "{}", meta.key);
        }
        for page in SettingsPage::ALL.into_iter().skip(1) {
            assert!(listed.contains(&Place::Page(page)), "{page:?}");
        }
        for view in [View::Models, View::Devices] {
            assert!(listed.contains(&Place::View(view)), "{view:?}");
        }
    }

    #[test]
    fn every_place_with_rows_names_them() {
        for place in Place::LISTS.into_iter().flatten() {
            assert!(!place.holds().is_empty(), "{place:?}");
        }
        assert_eq!(
            Place::Page(SettingsPage::Sound).holds(),
            "Microphone, Microphone boost, Clearer speech, Sounds, Sound volume, Mute other audio \
             while dictating"
        );
    }

    #[test]
    fn the_old_page_names_still_open_a_page() {
        assert_eq!(SettingsPage::from_key("audio"), Some(SettingsPage::Sound));
        assert_eq!(SettingsPage::from_key("advanced"), Some(SettingsPage::App));
        assert_eq!(SettingsPage::from_key("zebra"), None);
        for page in SettingsPage::ALL {
            assert_eq!(SettingsPage::from_key(page.key()), Some(page));
        }
    }
}
