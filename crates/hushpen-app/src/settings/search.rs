//! The registry of every setting: each row in page order, the card it is in, and the words a
//! search finds it by.

use super::Section;
use RowId::*;

impl RowId {
    /// Whether the row sits in the fold at the end of its card.
    pub(super) fn folded(self) -> bool {
        matches!(self, Gpu | Threads | Blend)
    }
}

/// One setting. A row may draw more than one line, such as a notice that belongs to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowId {
    HoldKey,
    HandsFree,
    PasteLast,
    /// The button at the top of Shortcuts.
    ResetShortcuts,
    CommandMode,
    ReadAloud,
    CleanSelection,
    Microphone,
    InputGain,
    Enhance,
    Sounds,
    CueVolume,
    MuteOutput,
    Language,
    MaxLength,
    ShowFlowBar,
    FlowBarPosition,
    FlowBarIdle,
    Rules,
    SpokenPunctuation,
    AiCleanup,
    AiModel,
    AiWhere,
    Profile,
    /// The View button of the profile in use.
    Prompt,
    SpeechModel,
    KeepLoaded,
    IdlePolicy,
    IdleMinutes,
    Gpu,
    Threads,
    AiSource,
    EndpointPreset,
    EndpointUrl,
    EndpointModel,
    EndpointKey,
    EndpointTest,
    Agents,
    Voice,
    ReadSpeed,
    ReadPreview,
    Blend,
    VoiceNotes,
    Meetings,
    MeetingsIgnored,
    Retention,
    ShareUsage,
    DataFolder,
    LaunchAtLogin,
    StartHidden,
    WindowSize,
    UpdateCheck,
    AutoInstall,
    UpdateStatus,
    About,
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
    pub(super) fn here(&self) -> bool {
        let calls = matches!(self.id, RowId::Meetings | RowId::MeetingsIgnored);
        self.here
            && self.id != RowId::VoiceNotes
            && (!calls || hushpen_platform::meeting_probe::supported())
    }

    /// Whether the list on General names the row as part of its page. A button at the side of
    /// something else is not named.
    pub(super) fn shows(&self) -> bool {
        self.here() && !matches!(self.id, RowId::Prompt | RowId::ResetShortcuts)
    }

    const fn under(self, row: RowId) -> Self {
        Self {
            requires: Some(row),
            ..self
        }
    }

    /// Only in a build whose model workers can use a GPU.
    const fn gpu_only(self) -> Self {
        Self {
            here: hushpen_engine::GPU_BUILT_IN,
            ..self
        }
    }

    /// Whether the label, a name of the card, or a keyword holds `word`, which is lower case.
    fn finds(&self, word: &str) -> bool {
        self.label.to_lowercase().contains(word)
            || self.section.title().to_lowercase().contains(word)
            || self.section.also().contains(word)
            || self.keywords.iter().any(|keyword| keyword.contains(word))
    }
}

const MEETING: &[&str] = &[
    "meeting", "call", "zoom", "teams", "meet", "slack", "discord", "webex", "facetime", "record",
    "ask",
];

const SHORTCUT: &[&str] = &["shortcut", "hotkey", "keyboard", "key", "disable"];
const ENDPOINT: &[&str] = &["endpoint", "server", "openai", "ollama", "lm studio"];
const MEMORY: &[&str] = &[
    "memory",
    "ram",
    "swap",
    "page out",
    "pageout",
    "unload",
    "when idle",
];

// The row keys keep the names of the sections they were in first: they are hook ids that scripts
// use.
pub static ROWS: &[RowMeta] = &[
    RowMeta::new(
        HoldKey,
        Section::Dictate,
        "shortcut.hold",
        "Hold to dictate",
        SHORTCUT,
    ),
    RowMeta::new(
        HandsFree,
        Section::Dictate,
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
        Section::Dictate,
        "shortcut.pasteLast",
        "Paste last transcript",
        SHORTCUT,
    ),
    RowMeta::new(
        ResetShortcuts,
        Section::Dictate,
        "shortcut.reset",
        "Default shortcuts",
        &["shortcut", "hotkey", "reset", "restore"],
    ),
    RowMeta::new(
        CommandMode,
        Section::SelectedText,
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
        ReadAloud,
        Section::SelectedText,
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
        Section::SelectedText,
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
        Microphone,
        Section::Microphone,
        "audio.mic",
        "Microphone",
        &["mic", "input", "device", "recording", "test"],
    ),
    RowMeta::new(
        InputGain,
        Section::Microphone,
        "audio.inputGain",
        "Microphone boost",
        &[
            "mic", "input", "gain", "boost", "volume", "louder", "quiet", "level",
        ],
    ),
    RowMeta::new(
        Enhance,
        Section::Microphone,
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
        Sounds,
        Section::Sounds,
        "audio.sounds",
        "Sounds",
        &["cue", "beep", "chime", "sound"],
    ),
    RowMeta::new(
        CueVolume,
        Section::Sounds,
        "audio.cueVolume",
        "Sound volume",
        &["cue", "volume", "loud", "beep", "sound"],
    ),
    RowMeta::new(
        MuteOutput,
        Section::Sounds,
        "audio.muteWhileDictating",
        "Mute other audio while dictating",
        &["mute", "silence", "music", "pause"],
    ),
    RowMeta::new(
        Language,
        Section::Speech,
        "dictation.language",
        "Language",
        &["spoken", "detect"],
    ),
    RowMeta::new(
        MaxLength,
        Section::Speech,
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
        ShowFlowBar,
        Section::Bar,
        "flowbar.enabled",
        "Show the dictation bar",
        &["overlay", "pill", "hud", "floating"],
    ),
    RowMeta::new(
        FlowBarPosition,
        Section::Bar,
        "flowbar.position",
        "Position",
        &["overlay", "top", "bottom", "place", "screen"],
    ),
    RowMeta::new(
        FlowBarIdle,
        Section::Bar,
        "flowbar.idle",
        "Show between dictations",
        &["overlay", "always", "visible", "idle"],
    ),
    RowMeta::new(
        Rules,
        Section::Text,
        "cleanup.rules",
        "Clean up text",
        &["filler", "um", "stutter", "rules", "format"],
    ),
    RowMeta::new(
        SpokenPunctuation,
        Section::Text,
        "cleanup.spokenPunctuation",
        "Spoken punctuation",
        &["comma", "period", "question mark", "new line"],
    ),
    RowMeta::new(
        AiCleanup,
        Section::AiCleanup,
        "cleanup.ai",
        "AI cleanup",
        &["llm", "language model"],
    ),
    RowMeta::new(
        AiModel,
        Section::AiCleanup,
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
        AiWhere,
        Section::AiCleanup,
        "cleanup.where",
        "Device for AI cleanup",
        &[],
    ),
    RowMeta::new(
        Profile,
        Section::Profile,
        "cleanup.profile",
        "Profile",
        &[
            "profile", "prompt", "style", "tone", "formal", "casual", "message", "email", "notes",
            "list", "auto", "research", "writing",
        ],
    ),
    RowMeta::new(
        Prompt,
        Section::Profile,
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
        SpeechModel,
        Section::Models,
        "dictation.model",
        "Speech model",
        &["tinyasr", "parakeet", "whisper", "accuracy", "download"],
    ),
    RowMeta::new(
        KeepLoaded,
        Section::Models,
        "engine.loadBeforeSpeak",
        "Keep the speech model loaded",
        &["memory", "ram", "load before you speak", "preload", "slow"],
    ),
    RowMeta::new(
        IdlePolicy,
        Section::Models,
        "engine.idlePolicy",
        "When the model is not used",
        MEMORY,
    ),
    RowMeta::new(
        IdleMinutes,
        Section::Models,
        "engine.idleMinutes",
        "Idle time",
        &[
            "memory", "ram", "swap", "page out", "pageout", "unload", "minutes", "timer",
        ],
    ),
    RowMeta::new(
        Gpu,
        Section::Models,
        "engine.gpu",
        "Use the GPU",
        &["gpu", "metal", "graphics", "acceleration", "speed", "slow"],
    )
    .gpu_only(),
    RowMeta::new(
        Threads,
        Section::Models,
        "engine.threads",
        "Threads",
        &["cpu", "cores", "threads", "speed", "performance", "slow"],
    ),
    RowMeta::new(
        AiSource,
        Section::Devices,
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
        EndpointPreset,
        Section::Devices,
        "cleanup.endpointPreset",
        "API service",
        ENDPOINT,
    )
    .under(AiSource),
    RowMeta::new(
        EndpointUrl,
        Section::Devices,
        "cleanup.endpointUrl",
        "Address",
        &["endpoint", "url", "host", "server"],
    )
    .under(AiSource),
    RowMeta::new(
        EndpointModel,
        Section::Devices,
        "cleanup.endpointModel",
        "Model",
        &["endpoint", "model name"],
    )
    .under(AiSource),
    RowMeta::new(
        EndpointKey,
        Section::Devices,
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
        Section::Devices,
        "cleanup.endpointTest",
        "Test connection",
        &["endpoint", "check", "connection"],
    )
    .under(AiSource),
    RowMeta::new(
        Agents,
        Section::Agents,
        "agents.enabled",
        "Agents",
        &[
            "agent",
            "claude",
            "codex",
            "cursor",
            "lm studio",
            "api",
            "server",
            "skill",
            "tools",
            "mcp",
        ],
    ),
    RowMeta::new(
        Voice,
        Section::Voice,
        "readAloud.voice",
        "Voice",
        &[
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
            "accent",
            "american",
            "british",
        ],
    ),
    RowMeta::new(
        ReadSpeed,
        Section::Voice,
        "readAloud.speed",
        "Speed",
        &["speak", "speech", "tts", "fast", "slow", "rate"],
    ),
    RowMeta::new(
        ReadPreview,
        Section::Voice,
        "readAloud.preview",
        "Preview",
        &["speak", "speech", "tts", "listen", "hear", "test", "sample"],
    ),
    RowMeta::new(
        Blend,
        Section::Voice,
        "readAloud.blend",
        "Mix voices",
        &["blend", "mix", "weight"],
    ),
    RowMeta::new(
        VoiceNotes,
        Section::Calls,
        "notes.detect",
        "Voice notes",
        &["note", "to-do", "todo", "reminder", "detect", "automatic"],
    ),
    RowMeta::new(
        Meetings,
        Section::Calls,
        "meetings.mode",
        "Record calls",
        MEETING,
    ),
    RowMeta::new(
        MeetingsIgnored,
        Section::Calls,
        "meetings.ignored",
        "Never record calls in",
        MEETING,
    )
    .under(Meetings),
    RowMeta::new(
        Retention,
        Section::YourData,
        "storage.retention",
        "Keep dictation audio",
        &["retention", "delete", "recordings", "history", "days"],
    ),
    RowMeta::new(
        ShareUsage,
        Section::YourData,
        "updates.shareUsage",
        "Share anonymous usage",
        &["telemetry", "analytics", "statistics"],
    ),
    RowMeta::new(
        DataFolder,
        Section::YourData,
        "storage.dataFolder",
        "Data folder",
        &["location", "path", "directory", "move", "disk"],
    ),
    RowMeta::new(
        LaunchAtLogin,
        Section::Start,
        "general.launchAtLogin",
        "Launch at login",
        &["login", "startup", "autostart", "boot", "open at login"],
    ),
    RowMeta::new(
        StartHidden,
        Section::Start,
        "general.startHidden",
        "Start hidden",
        &["startup", "tray", "menu bar", "background", "minimized"],
    ),
    RowMeta::new(
        WindowSize,
        Section::Window,
        "general.windowSize",
        "Window size",
        &["scale", "zoom", "bigger", "larger", "smaller", "percent"],
    ),
    RowMeta::new(
        UpdateCheck,
        Section::Updates,
        "updates.check",
        "Check for updates",
        &["update", "version", "release", "github"],
    ),
    RowMeta::new(
        AutoInstall,
        Section::Updates,
        "updates.autoInstall",
        "Install updates automatically",
        &["update", "auto", "download"],
    ),
    RowMeta::new(
        UpdateStatus,
        Section::Updates,
        "updates.status",
        "Check now",
        &["update", "version", "release notes", "restart"],
    ),
    RowMeta::new(
        About,
        Section::About,
        "app.about",
        "About Hushpen",
        &[
            "version", "website", "license", "support", "help", "contact",
        ],
    ),
];

/// The rows a query shows, in page order: every row of this platform whose label, card, or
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
    fn every_row_is_found_by_its_own_name() {
        for meta in ROWS.iter().filter(|meta| meta.here()) {
            assert!(visible(meta.label).contains(&meta.id), "{}", meta.key);
        }
    }

    #[test]
    fn a_label_matches_whatever_its_case() {
        assert_eq!(keys("LAUNCH"), ["general.launchAtLogin"]);
    }

    #[test]
    fn aliases_find_their_rows() {
        let microphone = ["audio.mic", "audio.inputGain", "audio.enhance"];
        assert_eq!(keys("mic"), microphone);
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
                "engine.loadBeforeSpeak",
                "readAloud.voice",
                "readAloud.speed",
                "readAloud.preview",
            ]
        );
        assert_eq!(keys("blend"), ["readAloud.blend"]);
        assert_eq!(
            keys("language"),
            ["dictation.language", "cleanup.ai", "readAloud.voice"]
        );
        for alias in ["mute", "silence", "music", "pause"] {
            assert_eq!(keys(alias), ["audio.muteWhileDictating"]);
        }
        for alias in ["swap", "unload", "page out", "pageout"] {
            assert_eq!(keys(alias), ["engine.idlePolicy", "engine.idleMinutes"]);
        }
        for alias in ["memory", "ram"] {
            assert_eq!(
                keys(alias)
                    .into_iter()
                    .filter(|key| key.starts_with("engine."))
                    .count(),
                3,
                "{alias}"
            );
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
    fn a_card_title_and_its_old_name_show_the_whole_card() {
        for query in ["dictation bar", "flow bar"] {
            assert_eq!(
                keys(query),
                ["flowbar.enabled", "flowbar.position", "flowbar.idle"],
                "{query}"
            );
        }
        assert!(keys("storage").contains(&"storage.dataFolder"));
        assert!(keys("privacy").contains(&"updates.shareUsage"));
        assert!(keys("speech engine").contains(&"engine.threads"));
        assert_eq!(keys("audio enhance"), ["audio.enhance"]);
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
    fn the_gpu_row_is_found_where_the_build_can_use_a_gpu() {
        let expected: &[&str] = if hushpen_engine::GPU_BUILT_IN {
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
