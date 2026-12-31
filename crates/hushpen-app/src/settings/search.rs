//! The row registry of the Settings list: every row in page order, its section, and the words a
//! search finds it by.

use super::Section::{
    self, Audio, Cleanup, Engine, FlowBar, General, Recording, Shortcuts, Storage, Updates,
};
use RowId::*;

impl RowId {
    pub(super) fn destination(self) -> Option<crate::views::View> {
        use crate::views::View;
        match self {
            IdlePolicy | IdleMinutes => Some(View::Models),
            AiSource | EndpointPreset | EndpointUrl | EndpointModel | EndpointKey
            | EndpointTest => Some(View::Devices),
            _ => None,
        }
    }

    /// Whether the row sits in the folded Advanced rows at the bottom of its page.
    pub(super) fn advanced(self) -> bool {
        matches!(
            self,
            FlowBarIdle | MaxLength | ResetShortcuts | Enhance | Blend
        )
    }
}

/// One row of the Settings list. A row may draw more than one line, such as the options of an
/// open picker or a notice that belongs to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowId {
    LaunchAtLogin,
    StartHidden,
    WindowSize,
    HoldKey,
    HandsFree,
    PasteLast,
    CommandMode,
    ReadAloud,
    CleanSelection,
    ResetShortcuts,
    /// The page shows it in the Dictation group above the list, so only a search draws it.
    Language,
    Microphone,
    InputGain,
    Enhance,
    MuteOutput,
    Sounds,
    CueVolume,
    MaxLength,
    Voice,
    ReadSpeed,
    ReadPreview,
    Blend,
    Rules,
    SpokenPunctuation,
    AiCleanup,
    AiSource,
    AiWhere,
    AiModel,
    EndpointPreset,
    EndpointUrl,
    EndpointModel,
    EndpointKey,
    EndpointTest,
    Profile,
    Prompt,
    Gpu,
    Threads,
    IdlePolicy,
    IdleMinutes,
    ShowFlowBar,
    FlowBarIdle,
    FlowBarPosition,
    DataFolder,
    Retention,
    VoiceNotes,
    Meetings,
    MeetingsIgnored,
    UpdateCheck,
    AutoInstall,
    UpdateStatus,
    ShareUsage,
}

pub struct RowMeta {
    pub id: RowId,
    pub section: Section,
    /// The name of the row in the `settings_view` hook state.
    pub key: &'static str,
    pub label: &'static str,
    /// Other words for the row, in lower case: aliases such as "mic" and "input".
    pub keywords: &'static [&'static str],
    /// The row this one shows under, such as the AI source for the endpoint fields. A search
    /// that finds this row shows that one too.
    pub requires: Option<RowId>,
    /// Whether this platform has the row.
    here: bool,
}

impl RowMeta {
    const fn new(
        id: RowId,
        section: Section,
        key: &'static str,
        label: &'static str,
        keywords: &'static [&'static str],
    ) -> Self {
        Self {
            id,
            section,
            key,
            label,
            keywords,
            requires: None,
            here: true,
        }
    }

    /// Whether this computer has the row. Calls need a system that can notice one, which is
    /// known only while the app runs. Voice notes is hidden with the Notes page; its saved
    /// choice stays.
    fn here(&self) -> bool {
        let calls = matches!(self.id, RowId::Meetings | RowId::MeetingsIgnored);
        self.here
            && self.id != RowId::VoiceNotes
            && (!calls || hushpen_platform::meeting_probe::supported())
    }

    const fn under(self, row: RowId) -> Self {
        Self {
            requires: Some(row),
            ..self
        }
    }

    const fn macos_only(self) -> Self {
        Self {
            here: hushpen_core::os::Os::current()
                .capabilities(false, false)
                .metal,
            ..self
        }
    }

    /// Whether the label, the section title, or a keyword holds `word`, which is lower case.
    fn finds(&self, word: &str) -> bool {
        self.label.to_lowercase().contains(word)
            || self.section.title().to_lowercase().contains(word)
            || self.keywords.iter().any(|keyword| keyword.contains(word))
    }
}

const MEETING: &[&str] = &[
    "meeting", "call", "zoom", "teams", "meet", "slack", "discord", "webex", "facetime", "record",
    "ask",
];

const SHORTCUT: &[&str] = &["shortcut", "hotkey", "keyboard", "key", "disable"];
const ENDPOINT: &[&str] = &["endpoint", "server", "openai", "ollama", "lm studio"];

pub static ROWS: &[RowMeta] = &[
    RowMeta::new(
        LaunchAtLogin,
        General,
        "general.launchAtLogin",
        "Launch at login",
        &["login", "startup", "autostart", "boot", "open at login"],
    ),
    RowMeta::new(
        StartHidden,
        General,
        "general.startHidden",
        "Start hidden",
        &["startup", "tray", "menu bar", "background", "minimized"],
    ),
    RowMeta::new(
        WindowSize,
        General,
        "general.windowSize",
        "Window size",
        &["scale", "zoom", "bigger", "larger", "smaller", "percent"],
    ),
    RowMeta::new(
        ShowFlowBar,
        FlowBar,
        "flowbar.enabled",
        "Show the dictation bar",
        &["overlay", "pill", "hud", "floating", "flow bar"],
    ),
    RowMeta::new(
        FlowBarIdle,
        FlowBar,
        "flowbar.idle",
        "Show between dictations",
        &["overlay", "always", "visible", "idle", "flow bar"],
    ),
    RowMeta::new(
        FlowBarPosition,
        FlowBar,
        "flowbar.position",
        "Position",
        &["overlay", "top", "bottom", "place", "flow bar"],
    ),
    RowMeta::new(
        UpdateCheck,
        Updates,
        "updates.check",
        "Check for updates",
        &["update", "version", "release", "github"],
    ),
    RowMeta::new(
        AutoInstall,
        Updates,
        "updates.autoInstall",
        "Install updates automatically",
        &["update", "auto", "download"],
    ),
    RowMeta::new(
        UpdateStatus,
        Updates,
        "updates.status",
        "Check now",
        &["update", "version", "release notes", "restart"],
    ),
    RowMeta::new(
        ShareUsage,
        Updates,
        "updates.shareUsage",
        "Share anonymous usage",
        &["privacy", "telemetry", "analytics", "statistics"],
    ),
    RowMeta::new(
        Language,
        Recording,
        "dictation.language",
        "Language",
        &["spoken", "detect"],
    ),
    // The row keys keep their old section names: they are hook ids that scripts use.
    RowMeta::new(
        MaxLength,
        Recording,
        "audio.maxMinutes",
        "Maximum length",
        &[
            "maximum",
            "limit",
            "length",
            "minutes",
            "hours",
            "never",
            "duration",
            "recording",
        ],
    ),
    RowMeta::new(
        Retention,
        Recording,
        "storage.retention",
        "Keep dictation audio",
        &["retention", "delete", "recordings", "history", "days"],
    ),
    RowMeta::new(
        VoiceNotes,
        Recording,
        "notes.detect",
        "Voice notes",
        &["note", "to-do", "todo", "reminder", "detect", "automatic"],
    ),
    RowMeta::new(
        Meetings,
        Recording,
        "meetings.mode",
        "Record calls",
        MEETING,
    ),
    RowMeta::new(
        MeetingsIgnored,
        Recording,
        "meetings.ignored",
        "Never record calls in",
        MEETING,
    )
    .under(Meetings),
    RowMeta::new(
        HoldKey,
        Shortcuts,
        "shortcut.hold",
        "Hold to dictate",
        SHORTCUT,
    ),
    RowMeta::new(
        HandsFree,
        Shortcuts,
        "shortcut.handsFree",
        "Dictate without holding a key",
        &[
            "shortcut",
            "hotkey",
            "keyboard",
            "key",
            "disable",
            "hands-free",
        ],
    ),
    RowMeta::new(
        PasteLast,
        Shortcuts,
        "shortcut.pasteLast",
        "Paste last transcript",
        SHORTCUT,
    ),
    RowMeta::new(
        ReadAloud,
        Shortcuts,
        "shortcut.readAloud",
        "Read aloud",
        &[
            "shortcut",
            "hotkey",
            "keyboard",
            "key",
            "disable",
            "speak",
            "voice",
            "selection",
        ],
    ),
    RowMeta::new(
        CleanSelection,
        Shortcuts,
        "shortcut.cleanSelection",
        "Clean up selection",
        &[
            "shortcut",
            "hotkey",
            "keyboard",
            "key",
            "disable",
            "cleanup",
            "fix",
            "selection",
        ],
    ),
    RowMeta::new(
        CommandMode,
        Shortcuts,
        "shortcut.command",
        "Edit by voice",
        &[
            "shortcut",
            "hotkey",
            "keyboard",
            "key",
            "disable",
            "command mode",
            "selected text",
        ],
    ),
    RowMeta::new(
        ResetShortcuts,
        Shortcuts,
        "shortcut.reset",
        "Default shortcuts",
        &["shortcut", "hotkey", "reset", "restore"],
    ),
    RowMeta::new(
        Microphone,
        Audio,
        "audio.mic",
        "Microphone",
        &["mic", "input", "device", "recording"],
    ),
    RowMeta::new(
        Enhance,
        Audio,
        "audio.enhance",
        "Clearer speech",
        &[
            "audio enhance",
            "enhance",
            "equalizer",
            "eq",
            "bass",
            "treble",
            "low cut",
            "noise",
            "clearer",
            "accent",
        ],
    ),
    RowMeta::new(
        MuteOutput,
        Audio,
        "audio.muteWhileDictating",
        "Mute other audio while dictating",
        &["mute", "silence", "music", "pause"],
    ),
    RowMeta::new(
        Sounds,
        Audio,
        "audio.sounds",
        "Sounds",
        &["cue", "beep", "chime", "sound"],
    ),
    RowMeta::new(
        CueVolume,
        Audio,
        "audio.cueVolume",
        "Sound volume",
        &["cue", "volume", "loud", "beep", "sound"],
    ),
    RowMeta::new(
        InputGain,
        Audio,
        "audio.inputGain",
        "Microphone boost",
        &[
            "mic",
            "microphone",
            "input",
            "gain",
            "boost",
            "volume",
            "louder",
            "quiet",
            "level",
        ],
    ),
    RowMeta::new(
        Voice,
        super::Section::ReadAloud,
        "readAloud.voice",
        "Voice",
        &[
            "read aloud",
            "speak",
            "speech",
            "tts",
            "text to speech",
            "kokoro",
            "phonon",
            "neutts",
            "clone",
            "your voices",
            "language",
            "model",
            "voice",
            "accent",
            "american",
            "british",
        ],
    ),
    RowMeta::new(
        ReadSpeed,
        super::Section::ReadAloud,
        "readAloud.speed",
        "Speed",
        &[
            "read aloud",
            "speak",
            "speech",
            "tts",
            "fast",
            "slow",
            "rate",
        ],
    ),
    RowMeta::new(
        ReadPreview,
        super::Section::ReadAloud,
        "readAloud.preview",
        "Preview",
        &[
            "read aloud",
            "speak",
            "speech",
            "tts",
            "listen",
            "hear",
            "test",
            "sample",
        ],
    ),
    RowMeta::new(
        Blend,
        super::Section::ReadAloud,
        "readAloud.blend",
        "Mix voices",
        &["read aloud", "blend", "mix", "weight"],
    ),
    RowMeta::new(
        Rules,
        Cleanup,
        "cleanup.rules",
        "Clean up text",
        &["filler", "um", "stutter", "rules", "format"],
    ),
    RowMeta::new(
        AiCleanup,
        Cleanup,
        "cleanup.ai",
        "AI cleanup",
        &["llm", "language model"],
    ),
    RowMeta::new(
        AiSource,
        Cleanup,
        "cleanup.provider",
        "Where AI cleanup runs",
        &[
            "ai source",
            "provider",
            "llm",
            "local",
            "endpoint",
            "server",
        ],
    ),
    RowMeta::new(
        AiModel,
        Cleanup,
        "cleanup.aiModel",
        "AI model",
        &[
            "llm",
            "download",
            "kirinki",
            "qwen",
            "s1-mini",
            "superwhisper",
        ],
    ),
    RowMeta::new(
        EndpointPreset,
        Cleanup,
        "cleanup.endpointPreset",
        "API service",
        ENDPOINT,
    )
    .under(AiSource),
    RowMeta::new(
        EndpointUrl,
        Cleanup,
        "cleanup.endpointUrl",
        "Address",
        &["endpoint", "url", "host", "server"],
    )
    .under(AiSource),
    RowMeta::new(
        EndpointModel,
        Cleanup,
        "cleanup.endpointModel",
        "Model",
        &["endpoint", "model name"],
    )
    .under(AiSource),
    RowMeta::new(
        EndpointKey,
        Cleanup,
        "cleanup.endpointKey",
        "API key",
        &[
            "endpoint",
            "key",
            "api",
            "credential",
            "token",
            "secret",
            "password",
        ],
    )
    .under(AiSource),
    RowMeta::new(
        EndpointTest,
        Cleanup,
        "cleanup.endpointTest",
        "Test connection",
        &["endpoint", "check", "connection"],
    )
    .under(AiSource),
    RowMeta::new(
        SpokenPunctuation,
        Cleanup,
        "cleanup.spokenPunctuation",
        "Spoken punctuation",
        &["comma", "period", "question mark", "new line"],
    ),
    RowMeta::new(
        AiWhere,
        Cleanup,
        "cleanup.where",
        "Device for AI cleanup",
        &[],
    ),
    RowMeta::new(
        Profile,
        Cleanup,
        "cleanup.profile",
        "Profile",
        &[
            "profile", "prompt", "style", "tone", "formal", "casual", "message", "email", "notes",
            "list", "auto", "research", "writing",
        ],
    ),
    RowMeta::new(
        Prompt,
        Cleanup,
        "cleanup.prompt",
        "Prompt",
        &[
            "prompt",
            "profile",
            "system prompt",
            "auto",
            "research",
            "writing",
            "instructions",
            "control line",
            "s1-mini",
            "qwen",
        ],
    ),
    RowMeta::new(
        Gpu,
        Engine,
        "engine.gpu",
        "Use the GPU",
        &["gpu", "metal", "graphics", "acceleration", "speed"],
    )
    // The Linux engine is built for the CPU only (D-19), so the switch would do nothing there.
    .macos_only(),
    RowMeta::new(
        Threads,
        Engine,
        "engine.threads",
        "Threads",
        &["cpu", "cores", "threads", "speed", "performance"],
    ),
    RowMeta::new(
        IdlePolicy,
        Engine,
        "engine.idlePolicy",
        "When the model is not used",
        &[
            "memory",
            "ram",
            "swap",
            "page out",
            "pageout",
            "unload",
            "model",
            "keep",
            "load before you speak",
            "preload",
            "when idle",
        ],
    ),
    RowMeta::new(
        IdleMinutes,
        Engine,
        "engine.idleMinutes",
        "Idle time",
        &[
            "memory", "ram", "swap", "page out", "pageout", "unload", "minutes", "timer",
        ],
    ),
    RowMeta::new(
        DataFolder,
        Storage,
        "storage.dataFolder",
        "Data folder",
        &["location", "path", "directory", "move", "disk"],
    ),
];

/// The rows a query shows, in page order: every row of this platform whose label, section, or
/// keywords hold each word of the query, and the rows those show under. An empty query shows
/// every row.
pub fn visible(query: &str) -> Vec<RowId> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let found: Vec<&RowMeta> = ROWS
        .iter()
        .filter(|meta| meta.here() && words.iter().all(|word| meta.finds(word)))
        .collect();
    ROWS.iter()
        .filter(|meta| {
            found
                .iter()
                .any(|hit| hit.id == meta.id || hit.requires == Some(meta.id))
        })
        .map(|meta| meta.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(query: &str) -> Vec<&'static str> {
        visible(query)
            .into_iter()
            .filter_map(|id| ROWS.iter().find(|meta| meta.id == id))
            .map(|meta| meta.key)
            .collect()
    }

    #[test]
    fn an_empty_query_shows_every_row_of_this_platform_in_page_order() {
        let here = ROWS.iter().filter(|meta| meta.here()).count();
        assert_eq!(visible("   ").len(), here);
        let order: Vec<usize> = ROWS
            .iter()
            .map(|meta| {
                Section::ALL
                    .iter()
                    .position(|s| *s == meta.section)
                    .unwrap_or(99)
            })
            .collect();
        assert!(order.windows(2).all(|pair| pair[0] <= pair[1]), "{order:?}");
    }

    #[test]
    fn a_label_matches_whatever_its_case() {
        assert_eq!(keys("LAUNCH"), ["general.launchAtLogin"]);
    }

    #[test]
    fn aliases_find_their_rows() {
        assert_eq!(keys("mic"), ["audio.mic", "audio.inputGain"]);
        assert_eq!(keys("input"), ["audio.mic", "audio.inputGain"]);
        assert_eq!(keys("boost"), ["audio.inputGain"]);
        assert_eq!(keys("gain"), ["audio.inputGain"]);
        assert_eq!(keys("autostart"), ["general.launchAtLogin"]);
        assert_eq!(
            keys("credential"),
            ["cleanup.provider", "cleanup.endpointKey"]
        );
        assert!(
            keys("hotkey")
                .iter()
                .all(|key| key.starts_with("shortcut."))
        );
        assert_eq!(keys("hotkey").len(), 7);
        assert_eq!(
            keys("speak"),
            [
                "shortcut.readAloud",
                "readAloud.voice",
                "readAloud.speed",
                "readAloud.preview",
                "engine.idlePolicy"
            ]
        );
        assert_eq!(keys("blend"), ["readAloud.blend"]);
        assert_eq!(
            keys("language"),
            ["dictation.language", "readAloud.voice", "cleanup.ai"]
        );
        for alias in ["mute", "silence", "music", "pause"] {
            assert_eq!(keys(alias), ["audio.muteWhileDictating"]);
        }
        for alias in ["swap", "unload", "memory", "ram", "page out", "pageout"] {
            assert_eq!(keys(alias), ["engine.idlePolicy", "engine.idleMinutes"]);
        }
        for alias in [
            "enhance",
            "equalizer",
            "eq",
            "bass",
            "treble",
            "low cut",
            "noise",
        ] {
            assert_eq!(keys(alias), ["audio.enhance"], "{alias}");
        }
    }

    #[test]
    fn a_section_title_shows_the_whole_section() {
        for query in ["dictation bar", "flow bar"] {
            assert_eq!(
                keys(query),
                ["flowbar.enabled", "flowbar.idle", "flowbar.position"],
                "{query}"
            );
        }
    }

    #[test]
    fn every_word_must_match() {
        assert_eq!(keys("api key"), ["cleanup.provider", "cleanup.endpointKey"]);
        assert!(keys("microphone gpu").is_empty());
    }

    #[test]
    fn a_row_under_another_brings_that_one_along() {
        assert_eq!(
            keys("ollama"),
            ["cleanup.provider", "cleanup.endpointPreset"]
        );
        assert_eq!(
            keys("endpoint"),
            [
                "cleanup.provider",
                "cleanup.endpointPreset",
                "cleanup.endpointUrl",
                "cleanup.endpointModel",
                "cleanup.endpointKey",
                "cleanup.endpointTest"
            ]
        );
    }

    #[test]
    fn the_gpu_row_is_found_on_macos_only() {
        let expected: &[&str] = if hushpen_core::os::Os::current()
            .capabilities(false, false)
            .metal
        {
            &["engine.gpu"]
        } else {
            &[]
        };
        assert_eq!(keys("gpu"), expected);
    }

    #[test]
    fn nothing_matches_a_word_no_row_knows() {
        assert!(visible("zebra").is_empty());
    }

    #[test]
    fn keys_and_ids_are_unique() {
        for (index, meta) in ROWS.iter().enumerate() {
            assert!(
                ROWS[index + 1..]
                    .iter()
                    .all(|other| other.key != meta.key && other.id != meta.id),
                "{}",
                meta.key
            );
        }
    }
}
