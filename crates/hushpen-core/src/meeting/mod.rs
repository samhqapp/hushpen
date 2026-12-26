//! Notices that a call started, from what a platform can see: which programs use the
//! microphone, and the window titles of the browsers among them.
//!
//! The platform side implements [`Probe`]. Everything else is here, so each app follows the same
//! rules: [`app_of`] names the meeting app, and [`Detector`] waits until a call is steady, speaks
//! up once, and stays quiet for a while after it.

mod detector;
pub mod pipewire;
mod prompt;
pub mod script;

pub use detector::{Detector, Event, Timing};
pub use prompt::{Effect, Limits, Mode, Moment, Prompter, Reply, StopReason};

/// Looks at the computer or the phone once. The app calls it every few seconds, off the thread
/// that draws.
pub trait Probe {
    fn snapshot(&mut self) -> Snapshot;
}

/// What a probe saw at one moment. It holds window titles, so it is never logged or saved.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The programs that take sound from a microphone now. The app itself is left out.
    pub using_mic: Vec<Program>,
    /// The system says a call is on without naming the app, as phones do.
    pub in_call: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Program {
    /// The file name on Windows and Linux (`Zoom.exe`), the bundle or package id elsewhere
    /// (`us.zoom.xos`).
    pub name: String,
    /// The titles of its visible windows. Only a browser needs them.
    pub titles: Vec<String>,
    /// It also plays sound. A call goes both ways, so this makes one surer.
    pub playing: bool,
    /// The process that started its others, to record only its sound. 0 where a system has none.
    pub process: u32,
}

impl Snapshot {
    /// The process that holds the microphone for `app`.
    pub fn process_of(&self, app: App) -> Option<u32> {
        self.using_mic
            .iter()
            .find(|program| program.process != 0 && app_of(program) == Some(app))
            .map(|program| program.process)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum App {
    Zoom,
    Teams,
    Meet,
    Slack,
    Discord,
    Webex,
    FaceTime,
    /// A call that the system reports without a name.
    Call,
}

impl App {
    pub const ALL: [App; 8] = [
        App::Zoom,
        App::Teams,
        App::Meet,
        App::Slack,
        App::Discord,
        App::Webex,
        App::FaceTime,
        App::Call,
    ];

    /// The value stored with a meeting and in the list of apps to leave alone.
    pub fn key(self) -> &'static str {
        match self {
            App::Zoom => "zoom",
            App::Teams => "teams",
            App::Meet => "meet",
            App::Slack => "slack",
            App::Discord => "discord",
            App::Webex => "webex",
            App::FaceTime => "facetime",
            App::Call => "call",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|app| app.key() == key)
    }

    /// What a question calls it: "Record this Zoom call?"
    pub fn noun(self) -> &'static str {
        match self {
            App::Zoom => "Zoom call",
            App::Teams => "Teams call",
            App::Meet => "Google Meet call",
            App::Slack => "Slack huddle",
            App::Discord => "Discord call",
            App::Webex => "Webex call",
            App::FaceTime => "FaceTime call",
            App::Call => "call",
        }
    }

    /// The title of the saved transcript.
    pub fn title(self) -> &'static str {
        match self {
            App::Zoom => "Zoom meeting",
            App::Teams => "Teams meeting",
            App::Meet => "Google Meet",
            App::Slack => "Slack huddle",
            App::Discord => "Discord call",
            App::Webex => "Webex meeting",
            App::FaceTime => "FaceTime call",
            App::Call => "Call",
        }
    }
}

/// Programs that use the microphone only for a call.
const MEETING_APPS: &[(&str, App)] = &[
    ("zoom", App::Zoom),
    ("zoom.real", App::Zoom),
    ("zoom workplace", App::Zoom),
    ("us.zoom.xos", App::Zoom),
    ("us.zoom.videomeetings", App::Zoom),
    ("teams", App::Teams),
    ("teams-for-linux", App::Teams),
    ("microsoft teams", App::Teams),
    ("ms-teams", App::Teams),
    ("ms-teams_modulehost", App::Teams),
    ("com.microsoft.teams", App::Teams),
    ("com.microsoft.teams2", App::Teams),
    ("com.google.android.apps.tachyon", App::Meet),
    ("com.google.meetings", App::Meet),
    ("com.google.android.apps.meetings", App::Meet),
    ("slack", App::Slack),
    ("com.tinyspeck.slackmacgap", App::Slack),
    ("com.slack", App::Slack),
    ("discord", App::Discord),
    ("discordptb", App::Discord),
    ("discordcanary", App::Discord),
    ("com.discord", App::Discord),
    ("com.hnc.discord", App::Discord),
    ("com.hnc.discordptb", App::Discord),
    ("com.hnc.discordcanary", App::Discord),
    ("webex", App::Webex),
    ("webexmta", App::Webex),
    ("ciscocollabhost", App::Webex),
    ("com.webex.meetingmanager", App::Webex),
    ("cisco-systems.spark", App::Webex),
    ("com.cisco.webexmeetingsapp", App::Webex),
    ("facetime", App::FaceTime),
    ("com.apple.facetime", App::FaceTime),
];

/// A browser is in a call only when a window title says so.
const BROWSERS: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "arc",
    "chromium",
    // Names on Linux.
    "google-chrome",
    "google-chrome-stable",
    "google chrome",
    "microsoft-edge",
    "microsoft-edge-stable",
    "safari",
    "brave-browser",
    "chromium-browser",
    "firefox-bin",
    "firefox-esr",
    "vivaldi-bin",
    // Bundle ids on macOS.
    "com.google.chrome",
    "com.google.chrome.beta",
    "com.google.chrome.canary",
    "org.chromium.chromium",
    "com.microsoft.edgemac",
    "com.microsoft.edgemac.beta",
    "org.mozilla.firefox",
    "org.mozilla.firefoxdeveloperedition",
    "org.mozilla.nightly",
    "com.brave.browser",
    "com.brave.browser.beta",
    "com.apple.safari",
    "com.apple.safaritechnologypreview",
    "com.apple.webkit.gpu",
    "com.apple.webkit.webcontent",
    "com.vivaldi.vivaldi",
    "company.thebrowser.browser",
    "com.operasoftware.opera",
];

/// Lower case, without the `.exe` of Windows.
fn plain_name(name: &str) -> String {
    let name = name
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

fn is_browser(name: &str) -> bool {
    BROWSERS.contains(&plain_name(name).as_str())
}

/// Whether a probe has to read the window titles of this program.
pub fn needs_titles(name: &str) -> bool {
    is_browser(name)
}

/// The call a program with an open microphone is in, or `None` for any other use of the
/// microphone, such as a recorder, a game, or a web page that takes dictation.
pub fn app_of(program: &Program) -> Option<App> {
    let name = plain_name(&program.name);
    if let Some((_, app)) = MEETING_APPS.iter().find(|(known, _)| *known == name) {
        return Some(*app);
    }
    is_browser(&name)
        .then(|| {
            program
                .titles
                .iter()
                .find_map(|title| call_in(title, program.playing))
        })
        .flatten()
}

/// The call a browser window shows. Meet writes "Meet - abc-defg-hij" or "Meet – Weekly sync",
/// so the mark after the word matters: "Meet the team" is a web page.
fn call_in(title: &str, playing: bool) -> Option<App> {
    let title = title.trim().to_lowercase();
    // A tab that has news starts with a count: "(2) Meet - …".
    let title = match title
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(") "))
    {
        Some((count, rest)) if !count.is_empty() && count.chars().all(|c| c.is_ascii_digit()) => {
            rest
        }
        _ => title.as_str(),
    };
    let named = |name: &str| {
        title.strip_prefix(name).is_some_and(|rest| {
            [" - ", " – ", " — ", " | "]
                .iter()
                .any(|mark| rest.starts_with(mark))
        })
    };
    // Match whole title components. A tutorial about "Microsoft Teams settings"
    // and a chat tab with a microphone open are weak evidence for a call.
    let component = |name: &str| {
        title
            .split(['|', '–', '—'])
            .flat_map(|part| part.split(" - "))
            .any(|part| part.trim() == name)
    };
    if named("meet") || named("google meet") || (playing && component("google meet")) {
        Some(App::Meet)
    } else if component("microsoft teams") && (playing || title.contains("meeting")) {
        Some(App::Teams)
    } else if title == "zoom meeting"
        || component("zoom meeting")
        || (playing && (component("zoom workplace") || component("zoom")))
    {
        Some(App::Zoom)
    } else if component("cisco webex meetings")
        || component("webex meeting")
        || (playing && component("webex"))
    {
        Some(App::Webex)
    } else if (component("slack") && title.split_whitespace().any(|word| word == "huddle"))
        || component("slack huddle")
    {
        Some(App::Slack)
    } else if playing && component("discord") {
        Some(App::Discord)
    } else if playing && component("facetime") {
        Some(App::FaceTime)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn program(name: &str, titles: &[&str]) -> Program {
        Program {
            name: name.into(),
            titles: titles.iter().map(|title| (*title).to_owned()).collect(),
            playing: true,
            process: 0,
        }
    }

    #[test]
    fn the_process_of_a_call_is_the_one_with_the_microphone() {
        let mut zoom = program("Zoom.exe", &[]);
        let recorder = Program {
            process: 4,
            ..program("obs64.exe", &[])
        };
        let mut seen = Snapshot {
            using_mic: vec![recorder, zoom.clone()],
            in_call: false,
        };
        assert_eq!(seen.process_of(App::Zoom), None, "no known process");
        zoom.process = 9;
        seen.using_mic.push(zoom);
        assert_eq!(seen.process_of(App::Zoom), Some(9));
        assert_eq!(seen.process_of(App::Teams), None);
    }

    #[test]
    fn a_meeting_app_with_the_microphone_is_a_call() {
        for (name, app) in [
            ("Zoom.exe", App::Zoom),
            ("us.zoom.xos", App::Zoom),
            ("zoom.real", App::Zoom),
            ("ms-teams.exe", App::Teams),
            ("ms-teams_modulehost.exe", App::Teams),
            ("com.microsoft.teams2", App::Teams),
            ("slack.exe", App::Slack),
            ("Discord.exe", App::Discord),
            ("com.hnc.discordptb", App::Discord),
            ("com.hnc.discordcanary", App::Discord),
            ("CiscoCollabHost.exe", App::Webex),
            ("com.apple.FaceTime", App::FaceTime),
            ("FaceTime", App::FaceTime),
            (r"C:\Apps\ms-teams.exe", App::Teams),
            ("/opt/zoom/zoom", App::Zoom),
            ("zoom", App::Zoom),
            ("teams-for-linux", App::Teams),
            ("Discord", App::Discord),
        ] {
            assert_eq!(app_of(&program(name, &[])), Some(app), "{name}");
        }
    }

    #[test]
    fn a_browser_is_a_call_only_by_its_title() {
        for (title, app) in [
            ("Meet - abc-defg-hij - Google Chrome", App::Meet),
            ("Meet - abc-defg-hij", App::Meet),
            ("(3) Meet – Weekly sync — Mozilla Firefox", App::Meet),
            ("Weekly sync | Microsoft Teams - Microsoft Edge", App::Teams),
            ("Microsoft Teams", App::Teams),
            ("Zoom Meeting - Google Chrome", App::Zoom),
            ("Zoom Meeting", App::Zoom),
            ("Zoom Workplace - Google Chrome", App::Zoom),
            ("Cisco Webex Meetings", App::Webex),
            ("Budget — Webex Meeting", App::Webex),
            ("Budget | Google Meet - Google Chrome", App::Meet),
            ("FaceTime - Google Chrome", App::FaceTime),
            ("Huddle | #general | Slack - Google Chrome", App::Slack),
            ("#general | My server | Discord - Brave", App::Discord),
        ] {
            assert_eq!(
                app_of(&program("chrome.exe", &[title])),
                Some(app),
                "{title}"
            );
        }
        for browser in [
            "com.apple.Safari",
            "com.apple.WebKit.GPU",
            "com.apple.WebKit.WebContent",
            "com.google.Chrome.beta",
            "org.mozilla.firefoxdeveloperedition",
            "google-chrome-stable",
            "brave-browser",
        ] {
            assert!(needs_titles(browser), "{browser}");
            assert_eq!(
                app_of(&program(browser, &["Meet - abc-defg-hij"])),
                Some(App::Meet),
                "{browser}"
            );
        }
        for title in [
            "Meet the team - Google Chrome",
            "How to use | Microsoft Teams settings",
            "Chat | Discordance",
            "How to huddle - Slack tips",
            "Meeting notes - Google Docs - Google Chrome",
            "Zoom lenses for beginners - Google Chrome",
            "(new) Meet - abc",
            "() Meet - abc",
            "Google Search - Google Chrome",
            "",
        ] {
            assert_eq!(app_of(&program("chrome.exe", &[title])), None, "{title}");
        }
        assert_eq!(app_of(&program("chrome.exe", &[])), None);
        for title in [
            "Chat | Microsoft Teams",
            "Discord | Friends",
            "Zoom Workplace",
        ] {
            let mut browser = program("microsoft-edge-stable", &[title]);
            browser.playing = false;
            assert_eq!(app_of(&browser), None, "{title}");
        }
    }

    #[test]
    fn any_other_program_with_the_microphone_is_no_call() {
        for name in [
            "obs64.exe",
            "Audacity.exe",
            "zoomtext.exe",
            "notepad.exe",
            "",
        ] {
            let titles = ["Meet - abc-defg-hij"];
            assert_eq!(app_of(&program(name, &titles)), None, "{name}");
            assert!(!needs_titles(name), "{name}");
        }
        assert!(needs_titles("MSEDGE.EXE"));
        assert!(!needs_titles("Zoom.exe"));
    }
}
