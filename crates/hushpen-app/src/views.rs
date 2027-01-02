//! The main views, in sidebar order.

use gpui_kit::assets::IconName;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Home,
    History,
    /// An open meeting from History. The list of voice notes behind it has no way in from the
    /// app; the saved notes stay in the database.
    Notes,
    /// Audio and video files to transcribe.
    Manual,
    /// Text that is read aloud.
    TalkBack,
    /// What the other tools on this computer may use.
    Agents,
    Dictionary,
    Models,
    Devices,
    Settings,
    About,
}

impl View {
    pub const ALL: [View; 11] = [
        View::Home,
        View::History,
        View::Notes,
        View::Manual,
        View::TalkBack,
        View::Agents,
        View::Dictionary,
        View::Models,
        View::Devices,
        View::Settings,
        View::About,
    ];

    /// The rows of the sidebar. Manual has none: it opens from the Transcribe tab on Home, and its
    /// title stays Home. Notes has none: a meeting opens from History.
    /// Models, Devices and About open from Settings. Agents shows only while its switch is on.
    pub const SIDEBAR: [View; 6] = [
        View::Home,
        View::History,
        View::TalkBack,
        View::Agents,
        View::Dictionary,
        View::Settings,
    ];

    /// Whether the view is part of Settings: its own pages, and the three views that open from
    /// them. The Settings row of the sidebar is lit for all of them.
    pub fn in_settings(self) -> bool {
        matches!(
            self,
            View::Models | View::Devices | View::Settings | View::About
        )
    }

    /// Name shown in the sidebar and as the view title.
    pub fn title(self) -> &'static str {
        match self {
            View::Home => "Home",
            View::History => "History",
            View::Notes => "Meeting",
            View::Manual => "Manual",
            View::TalkBack => "Talk back",
            View::Agents => "Agents",
            View::Dictionary => "Dictionary",
            View::Models => "Models",
            View::Devices => "Devices",
            View::Settings => "Settings",
            View::About => "About",
        }
    }

    /// The few words beside the title that say what the view is for.
    pub fn subtitle(self) -> &'static str {
        match self {
            View::Home => "Your dictation at a glance",
            View::Manual => "Audio and video files to text",
            View::TalkBack => "Your text, read aloud",
            View::Agents => "Let other tools use Hushpen",
            View::History => "Everything you said, newest first",
            View::Notes => "Your notes and recorded calls",
            View::Dictionary => "Names and words Hushpen should know",
            View::Models => "What turns your speech into text",
            View::Devices => "Other computers that do the work",
            View::Settings => "Every setting that matches",
            View::About => "The app and its version",
        }
    }

    /// Lower-case name used in test hook ids and in the saved last view. Manual keeps `files`,
    /// its name before the rename, so hook scripts, pixel baselines, and saved settings still
    /// find it.
    pub fn key(self) -> &'static str {
        match self {
            View::Home => "home",
            View::History => "history",
            View::Notes => "notes",
            View::Manual => "files",
            View::TalkBack => "talkback",
            View::Agents => "agents",
            View::Dictionary => "dictionary",
            View::Models => "models",
            View::Devices => "devices",
            View::Settings => "settings",
            View::About => "about",
        }
    }

    /// The view of a key, or of `manual`, the name Manual shows.
    pub fn from_key(key: &str) -> Option<View> {
        if key == "manual" {
            return Some(View::Manual);
        }
        Self::ALL.into_iter().find(|view| view.key() == key)
    }

    pub fn icon(self) -> IconName {
        match self {
            View::Home => IconName::House,
            View::History => IconName::Clock,
            View::Notes => IconName::NotebookPen,
            View::Manual => IconName::Files,
            View::TalkBack => IconName::Speech,
            View::Agents => IconName::Bot,
            View::Dictionary => IconName::BookA,
            View::Models => IconName::Cpu,
            View::Devices => IconName::Smartphone,
            View::Settings => IconName::Settings,
            View::About => IconName::Info,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|view| *view == self).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_order_is_home_to_about() {
        let titles: Vec<_> = View::ALL.iter().map(|view| view.title()).collect();
        assert_eq!(
            titles,
            [
                "Home",
                "History",
                "Meeting",
                "Manual",
                "Talk back",
                "Agents",
                "Dictionary",
                "Models",
                "Devices",
                "Settings",
                "About"
            ]
        );
    }

    #[test]
    fn the_sidebar_has_six_rows_and_leaves_the_rest_to_settings() {
        assert_eq!(
            View::SIDEBAR,
            [
                View::Home,
                View::History,
                View::TalkBack,
                View::Agents,
                View::Dictionary,
                View::Settings
            ]
        );
        let in_settings: Vec<_> = View::ALL.into_iter().filter(|v| v.in_settings()).collect();
        assert_eq!(
            in_settings,
            [View::Models, View::Devices, View::Settings, View::About]
        );
    }

    #[test]
    fn hook_keys_are_unique_lower_case_names() {
        let mut keys: Vec<_> = View::ALL.iter().map(|view| view.key()).collect();
        for (view, key) in View::ALL.iter().zip(&keys) {
            let name = match view {
                View::Manual => "files",
                View::Notes => "notes",
                View::TalkBack => "talkback",
                _ => view.title(),
            };
            assert_eq!(*key, name.to_lowercase());
        }
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), View::ALL.len());
    }

    #[test]
    fn from_key_finds_every_view_and_nothing_else() {
        for view in View::ALL {
            assert_eq!(View::from_key(view.key()), Some(view));
        }
        assert_eq!(View::from_key("manual"), Some(View::Manual));
        assert_eq!(View::from_key("Home"), None);
        assert_eq!(View::from_key(""), None);
        assert_eq!(View::from_key("nowhere"), None);
    }

    #[test]
    fn index_matches_position() {
        for (i, view) in View::ALL.iter().enumerate() {
            assert_eq!(view.index(), i);
        }
    }
}
