//! `config/settings.json`: `{"schemaVersion": 5, "values": {...}}`.
//!
//! Values are flat dotted keys from the registry. Keys the registry does not
//! know are kept under `values._unknown`. Every write goes through a temp
//! file and a rename, so a crash never leaves a half-written file.

#[cfg(test)]
mod defaults_guard;
mod registry;
mod remote;

pub use remote::{RemoteDevice, RemoteEndpoint, RemoteSettings, Routes, Transport};

use crate::data_dir::Os;
use crate::{Error, Result, atomic, time};
use hushpen_core::shortcut::BUILT_IN_HANDS_FREE;
use registry::{REGISTRY, Spec};
use serde_json::{Map, Value, json};
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// 2: the Input boost default went from 100% to 150% and the Sound volume default from 50% to
/// 25%. Older files stored every default, so [`OLD_DEFAULTS`] values are dropped once.
/// 3: the Sound volume default went from 25% to 12.5%.
/// 4: the hands-free default on macOS went from the built-in gestures to Option+Tab.
/// 5: paired devices and model routes, disabled until the user turns them on.
/// 6: new installs default to Nemotron Unified. An older file with no speech choice is pinned to
/// Parakeet v3, so an existing user keeps the model they have instead of a 939 MB download.
/// 7: new installs default to Cohere Transcribe 2 Nano. A schema 6 file with no speech choice
/// is pinned to Nemotron Unified, the default it had.
/// 8: the Sound volume default went from 12.5% to 5%.
/// 9: Kokoro is the only read aloud engine; the two-voice mix became a blend of more voices.
/// 10: eager cleanup (D-64) went from off to on. A build in between wrote the off default to
/// the file, and it kept that dictation's whole text for after Stop.
/// 11: TinyASR became the speech default. An install with no choice keeps Cohere Nano.
/// 12: the GPU default on Windows went from off to on. The switch was hidden there before.
const SCHEMA_VERSION: i64 = 12;
const SPEECH_KEY: &str = "dictation.modelId";
const BLEND_KEY: &str = "readAloud.voice.kokoroBlend";
const WEIGHT_KEY: &str = "readAloud.voice.kokoroWeight";
const UNKNOWN_KEY: &str = "_unknown";

/// A stored value, as it was written when it was the default.
enum Old {
    Number(f64),
    Text(&'static str),
    Bool(bool),
}

impl Old {
    fn is(&self, value: &Value) -> bool {
        match self {
            Old::Number(old) => value.as_f64() == Some(*old),
            Old::Text(old) => value.as_str() == Some(*old),
            Old::Bool(old) => value.as_bool() == Some(*old),
        }
    }
}

/// Defaults that changed: the key, the old default, and the schema version that replaced it. A
/// file older than that version that still stores the old default never had it chosen by the
/// user, so the new default applies, unless another shortcut already holds its keys.
const OLD_DEFAULTS: [(&str, Old, i64); 7] = [
    ("audio.inputGain", Old::Number(1.0), 2),
    ("audio.cueVolume", Old::Number(0.5), 2),
    ("audio.cueVolume", Old::Number(0.25), 3),
    ("audio.cueVolume", Old::Number(0.125), 8),
    // Linux keeps the gestures as its default, so there this changes nothing.
    ("shortcut.handsFree", Old::Text(BUILT_IN_HANDS_FREE), 4),
    ("cleanup.llm.eager", Old::Bool(false), 10),
    // Only on Windows (see `parse`): elsewhere off was the user's choice.
    ("engine.useGpu", Old::Bool(false), 12),
];

/// The smallest and the largest number the registry accepts for `key`, or `None` when the key
/// is not numeric.
pub fn range(key: &str) -> Option<RangeInclusive<f64>> {
    registry::find(key)?.range()
}

type AgentChange = Box<dyn Fn(&Map<String, Value>) + Send + Sync>;

pub struct SettingsStore {
    agent_change: std::sync::OnceLock<AgentChange>,
    path: PathBuf,
    state: Mutex<State>,
    /// The state holds a [`SettingsStore::set_internal_later`] value that the file does not.
    unsaved: AtomicBool,
    /// Set while the data folder moves: nothing is written to the file.
    frozen: AtomicBool,
}

#[derive(Clone)]
struct State {
    schema_version: i64,
    values: Map<String, Value>,
    unknown: Map<String, Value>,
}

impl State {
    fn defaults(os: Os) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            values: REGISTRY
                .iter()
                .map(|spec| (spec.key.to_string(), spec.default_value(os)))
                .collect(),
            unknown: Map::new(),
        }
    }

    fn to_document(&self) -> Value {
        let mut values = self.values.clone();
        if !self.unknown.is_empty() {
            values.insert(UNKNOWN_KEY.into(), Value::Object(self.unknown.clone()));
        }
        json!({"schemaVersion": self.schema_version, "values": values})
    }
}

impl SettingsStore {
    /// Opens `<config_dir>/settings.json`. A missing file is created with
    /// defaults. A file that is not a settings document is renamed to
    /// `settings.json.corrupt-<ms>`, defaults are written, and one
    /// `SETTINGS_CORRUPT` line is logged.
    pub fn open(config_dir: &Path) -> Result<Self> {
        fs::create_dir_all(config_dir)
            .map_err(|e| Error::io(format!("could not create {}", config_dir.display()), e))?;
        let path = config_dir.join("settings.json");
        let (state, needs_write) = match fs::read(&path) {
            Ok(bytes) => match parse(&bytes, Os::current()) {
                Some((state, changed)) => (state, changed),
                None => {
                    back_up_corrupt(&path)?;
                    (State::defaults(Os::current()), true)
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (State::defaults(Os::current()), true)
            }
            Err(error) => {
                return Err(Error::io(
                    format!("could not read {}", path.display()),
                    error,
                ));
            }
        };
        let store = Self {
            agent_change: Default::default(),
            path,
            state: Mutex::new(state),
            unsaved: AtomicBool::new(false),
            frozen: AtomicBool::new(false),
        };
        if needs_write {
            store.persist(&store.lock())?;
        }
        Ok(store)
    }

    /// Install the desktop listener once and apply the saved permissions immediately.
    pub fn watch_agents(&self, apply: impl Fn(&Map<String, Value>) + Send + Sync + 'static) {
        let state = self.lock();
        self.agent_change.get_or_init(|| Box::new(apply))(&state.values);
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.lock().values.get(key).cloned()
    }

    /// A milliseconds setting such as `cleanup.llm.timeoutMs`. The registry default is the one
    /// fallback, for a key that holds no number.
    pub fn millis(&self, key: &str) -> Duration {
        let ms = self
            .get(key)
            .or_else(|| Some(registry::find(key)?.default_value(Os::current())))
            .and_then(|value| value.as_u64())
            .unwrap_or_default();
        Duration::from_millis(ms)
    }

    /// A copy of every known key and its current value.
    pub fn values(&self) -> Map<String, Value> {
        self.lock().values.clone()
    }

    /// Sets a user-facing key. Internal keys are refused.
    pub fn set(&self, key: &str, value: Value) -> Result<()> {
        self.set_checked(key, value, false, |next| self.persist(next))
    }

    /// Sets an internal key such as `onboarding.step`. Views never call this.
    pub fn set_internal(&self, key: &str, value: Value) -> Result<()> {
        self.set_checked(key, value, true, |next| self.persist(next))
    }

    /// Sets an internal key whose loss costs nothing, such as the page that was open last. A
    /// save waits for the disk, up to 400 ms on a busy one, and these change in the middle of a
    /// click, so the file gets them with the next save or [`Self::flush`].
    pub fn set_internal_later(&self, key: &str, value: Value) -> Result<()> {
        self.set_checked(key, value, true, |_| {
            self.unsaved.store(true, Ordering::Relaxed);
            Ok(())
        })
    }

    /// Writes what [`Self::set_internal_later`] left, at quit.
    pub fn flush(&self) -> Result<()> {
        let state = self.lock();
        if self.unsaved.load(Ordering::Relaxed) {
            self.persist(&state)?;
        }
        Ok(())
    }

    /// Refuses every write of the file while on. A data folder move turns it on, so no change
    /// lands in the old folder after the copy started.
    pub fn freeze(&self, on: bool) {
        self.frozen.store(on, Ordering::Relaxed);
    }

    pub fn unknown(&self) -> Map<String, Value> {
        self.lock().unknown.clone()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn set_checked(
        &self,
        key: &str,
        value: Value,
        internal: bool,
        save: impl FnOnce(&State) -> Result<()>,
    ) -> Result<()> {
        let spec = registry::find(key).ok_or_else(|| Error::UnknownSetting(key.into()))?;
        if spec.internal != internal {
            return Err(Error::InvalidSetting(key.into()));
        }
        let cleaned = spec
            .sanitize(&value)
            .ok_or_else(|| Error::InvalidSetting(key.into()))?;
        let mut state = self.lock();
        let mut next = state.clone();
        next.values.insert(key.into(), cleaned);
        // Picking a position preset replaces a dragged position; both land in one write.
        if key == "overlay.position" {
            next.values.insert("overlay.customPos".into(), Value::Null);
        }
        if key.starts_with("remote.") {
            remote::normalize_routes(&mut next.values);
        }
        save(&next)?;
        *state = next;
        if key.starts_with("agents.")
            && let Some(apply) = self.agent_change.get()
        {
            apply(&state.values);
        }
        Ok(())
    }

    fn persist(&self, state: &State) -> Result<()> {
        if self.frozen.load(Ordering::Relaxed) {
            return Err(Error::MoveFailed(
                "settings are not saved while the data folder moves".into(),
            ));
        }
        let mut text = serde_json::to_string_pretty(&state.to_document())
            .map_err(|e| Error::io("could not encode settings", e.into()))?;
        text.push('\n');
        atomic::write(&self.path, text.as_bytes())?;
        self.unsaved.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Parses a settings document with the defaults of `os`. `None` means it is not one (corrupt).
/// The flag says whether cleaning changed anything, so the file should be rewritten.
fn parse(bytes: &[u8], os: Os) -> Option<(State, bool)> {
    let document: Value = serde_json::from_slice(bytes).ok()?;
    let schema_version = document
        .get("schemaVersion")?
        .as_i64()
        .filter(|v| *v >= 1)?;
    let original = document.get("values")?.as_object()?;
    let mut migrated = original.clone();
    remote::drop_phones(&mut migrated);
    remote::drop_unreadable(&mut migrated);
    let stored = &migrated;

    let mut changed = stored != original;
    let mut state = State::defaults(os);
    // A file from a newer build keeps its version; an older one is migrated and stamped.
    state.schema_version = schema_version.max(SCHEMA_VERSION);
    changed |= schema_version < SCHEMA_VERSION;
    if let Some(Value::Object(previous)) = stored.get(UNKNOWN_KEY) {
        state.unknown = previous.clone();
    } else if stored.contains_key(UNKNOWN_KEY) {
        changed = true;
    }
    for (key, value) in stored {
        if key == UNKNOWN_KEY {
            continue;
        }
        match registry::find(key) {
            Some(spec) => match spec.sanitize(value) {
                Some(_)
                    if OLD_DEFAULTS.iter().any(|(old_key, old, replaced_in)| {
                        key == old_key && schema_version < *replaced_in && old.is(value)
                    }) && (key != "engine.useGpu" || os == Os::Windows)
                        && !registry::default_is_taken(key, stored, os) =>
                {
                    changed = true;
                }
                Some(cleaned) => {
                    changed |= &cleaned != value;
                    state.values.insert(key.clone(), cleaned);
                }
                None => {
                    log::warn!("SETTINGS_VALUE_RESET {key}");
                    changed = true;
                }
            },
            None => {
                state.unknown.insert(key.clone(), value.clone());
                changed = true;
            }
        }
    }
    // An empty choice ran the catalog default of its schema, so it is pinned to that model.
    let pinned = match schema_version {
        ..6 => Some(hushpen_core::catalog::SPEECH_DEFAULT),
        6 => Some(hushpen_core::catalog::SPEECH_UNIFIED),
        7..11 => Some(hushpen_core::catalog::SPEECH_NANO),
        _ => None,
    };
    if let Some(pinned) = pinned
        && state
            .values
            .get(SPEECH_KEY)
            .and_then(Value::as_str)
            .is_some_and(|id| id.trim().is_empty())
    {
        state.values.insert(SPEECH_KEY.into(), json!(pinned));
        changed = true;
    }
    // The mix of schema 8 (one voice blended in at 10% to 90%) becomes a blend with the same
    // shares. The old keys, like the engine choice, stay in the unknown map.
    if !stored.contains_key(BLEND_KEY)
        && let Some(mix) = stored
            .get("readAloud.voice.kokoroMix")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty() && !id.contains([':', '+']))
    {
        let percent = stored
            .get("readAloud.voice.kokoroMixPercent")
            .and_then(Value::as_i64)
            .unwrap_or(50)
            .clamp(10, 90);
        state
            .values
            .insert(BLEND_KEY.into(), json!(format!("{mix}:{percent}")));
        state.values.insert(WEIGHT_KEY.into(), json!(100 - percent));
        changed = true;
    }
    changed |= REGISTRY
        .iter()
        .any(|Spec { key, .. }| !stored.contains_key(*key));
    let routes = state.values.get("remote.routes").cloned();
    remote::normalize_routes(&mut state.values);
    changed |= routes.as_ref() != state.values.get("remote.routes");
    Some((state, changed))
}

fn back_up_corrupt(path: &Path) -> Result<()> {
    let mut stamp = time::now_unix_ms();
    let backup = loop {
        let candidate = PathBuf::from(format!("{}.corrupt-{stamp}", path.display()));
        if !candidate.exists() {
            break candidate;
        }
        stamp += 1;
    };
    fs::rename(path, &backup).map_err(|e| {
        Error::io(
            format!("could not back up the corrupt {}", path.display()),
            e,
        )
    })?;
    log::warn!(
        "SETTINGS_CORRUPT settings.json was not valid; kept as {} and reset to defaults",
        backup.file_name().unwrap_or_default().to_string_lossy()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_timeout_accepts_zero_or_half_a_second_to_ten_minutes() {
        let root = tempfile::tempdir().unwrap();
        let settings = SettingsStore::open(root.path()).unwrap();
        let key = "cleanup.llm.endpointTimeoutMs";
        assert_eq!(settings.millis(key), Duration::from_secs(6));
        for ms in [0, 500, 600_000] {
            settings.set(key, json!(ms)).unwrap();
            assert_eq!(settings.millis(key), Duration::from_millis(ms));
        }
        for ms in [1, 200, 499, 600_001] {
            assert!(settings.set(key, json!(ms)).is_err());
        }
    }

    #[test]
    fn mute_and_idle_choices_survive_reopening_the_settings() {
        let root = tempfile::tempdir().unwrap();
        let settings = SettingsStore::open(root.path()).unwrap();
        settings
            .set("audio.muteWhileDictating", json!(false))
            .unwrap();
        settings.set("engine.idlePolicy", json!("pageout")).unwrap();
        settings.set("engine.idleMinutes", json!(30)).unwrap();
        drop(settings);
        let settings = SettingsStore::open(root.path()).unwrap();
        assert_eq!(settings.get("audio.muteWhileDictating"), Some(json!(false)));
        assert_eq!(settings.get("engine.idlePolicy"), Some(json!("pageout")));
        assert_eq!(settings.get("engine.idleMinutes"), Some(json!(30)));
    }

    #[test]
    fn an_existing_install_keeps_parakeet_and_a_new_one_gets_the_catalog_default() {
        use hushpen_core::catalog::SPEECH_DEFAULT;
        let stored = |values: Value| {
            let bytes = json!({"schemaVersion": 5, "values": values}).to_string();
            parse(bytes.as_bytes(), Os::Mac).unwrap().0.values[SPEECH_KEY].clone()
        };
        assert_eq!(stored(json!({SPEECH_KEY: ""})), json!(SPEECH_DEFAULT));
        assert_eq!(stored(json!({})), json!(SPEECH_DEFAULT));
        assert_eq!(
            stored(json!({SPEECH_KEY: "small-q5_1"})),
            json!("small-q5_1")
        );
        // A fresh install stores no choice, so the catalog default (TinyASR) applies.
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            SettingsStore::open(root.path()).unwrap().get(SPEECH_KEY),
            Some(json!(""))
        );
        // A schema 6 install with no choice ran Nemotron Unified and keeps it.
        let bytes = json!({"schemaVersion": 6, "values": {SPEECH_KEY: ""}}).to_string();
        assert_eq!(
            parse(bytes.as_bytes(), Os::Mac).unwrap().0.values[SPEECH_KEY],
            json!(hushpen_core::catalog::SPEECH_UNIFIED)
        );
        let bytes = json!({"schemaVersion": 6, "values": {SPEECH_KEY: "base-q5_1"}}).to_string();
        assert_eq!(
            parse(bytes.as_bytes(), Os::Mac).unwrap().0.values[SPEECH_KEY],
            json!("base-q5_1")
        );
        // Schema 7 to 10 ran Cohere Nano.
        for schema in 7..=10 {
            let bytes = json!({"schemaVersion": schema, "values": {SPEECH_KEY: ""}}).to_string();
            assert_eq!(
                parse(bytes.as_bytes(), Os::Mac).unwrap().0.values[SPEECH_KEY],
                json!(hushpen_core::catalog::SPEECH_NANO)
            );
        }
        // Once migrated, an empty choice stays empty.
        let bytes = json!({"schemaVersion": 11, "values": {SPEECH_KEY: ""}}).to_string();
        assert_eq!(
            parse(bytes.as_bytes(), Os::Mac).unwrap().0.values[SPEECH_KEY],
            json!("")
        );
    }

    #[test]
    fn a_chatterbox_choice_and_a_two_voice_mix_move_to_kokoro_and_a_blend() {
        let migrated = |values: Value| {
            let bytes = json!({"schemaVersion": 8, "values": values}).to_string();
            parse(bytes.as_bytes(), Os::Mac).unwrap().0
        };
        let state = migrated(json!({
            "readAloud.engine": "chatterbox-turbo",
            "readAloud.voice.chatterbox": "a1",
            "readAloud.voice.kokoro": "af_heart",
            "readAloud.voice.kokoroMix": "am_adam",
            "readAloud.voice.kokoroMixPercent": 30,
        }));
        assert_eq!(state.values[BLEND_KEY], json!("am_adam:30"));
        assert_eq!(state.values[WEIGHT_KEY], json!(70));
        assert_eq!(state.values["readAloud.voice.kokoro"], json!("af_heart"));
        assert!(!state.values.contains_key("readAloud.engine"));
        assert_eq!(state.unknown["readAloud.engine"], json!("chatterbox-turbo"));
        // No mix, and a blend already set, are left as they are.
        let plain = migrated(json!({"readAloud.voice.kokoroMix": ""}));
        assert_eq!(plain.values[BLEND_KEY], json!(""));
        assert_eq!(plain.values[WEIGHT_KEY], json!(50));
        let kept = migrated(json!({
            "readAloud.voice.kokoroMix": "am_adam",
            BLEND_KEY: "bf_emma:40",
            WEIGHT_KEY: 60,
        }));
        assert_eq!(kept.values[BLEND_KEY], json!("bf_emma:40"));
        assert_eq!(kept.values[WEIGHT_KEY], json!(60));
    }

    #[test]
    fn eager_cleanup_stored_off_by_the_old_default_turns_on_once() {
        let eager = |version: i64| {
            let values = json!({"cleanup.llm.eager": false});
            let bytes = json!({"schemaVersion": version, "values": values}).to_string();
            parse(bytes.as_bytes(), Os::Mac).unwrap().0.values["cleanup.llm.eager"].clone()
        };
        // A schema 9 file kept the off default from the build that shipped it off.
        assert_eq!(eager(9), json!(true));
        // After the migration, off is a choice and stays.
        assert_eq!(eager(10), json!(false));
    }

    #[test]
    fn a_stored_gpu_off_turns_on_once_on_windows_and_stays_off_on_a_mac() {
        let stored = |version: i64, os: Os| {
            let bytes =
                json!({"schemaVersion": version, "values": {"engine.useGpu": false}}).to_string();
            let (state, _) = parse(bytes.as_bytes(), os).unwrap();
            state.values["engine.useGpu"].clone()
        };
        assert_eq!(stored(11, Os::Windows), json!(true));
        assert_eq!(stored(12, Os::Windows), json!(false));
        assert_eq!(stored(11, Os::Mac), json!(false));
        assert_eq!(stored(11, Os::Linux), json!(false));
    }

    fn stored_hands_free(version: i64, values: Value, os: Os) -> Value {
        let bytes = json!({"schemaVersion": version, "values": values}).to_string();
        let (state, _) = parse(bytes.as_bytes(), os).unwrap();
        state.values["shortcut.handsFree"].clone()
    }

    #[test]
    fn the_old_hands_free_default_becomes_option_tab_on_a_mac_and_stays_on_linux() {
        let old = json!({"shortcut.handsFree": BUILT_IN_HANDS_FREE});
        assert_eq!(
            stored_hands_free(3, old.clone(), Os::Mac),
            json!("Option+Tab")
        );
        assert_eq!(
            stored_hands_free(3, old, Os::Linux),
            json!(BUILT_IN_HANDS_FREE)
        );
    }

    #[test]
    fn a_hands_free_shortcut_the_user_picked_survives_the_migration() {
        let recorded = json!({"shortcut.handsFree": "Ctrl+Option+H"});
        assert_eq!(
            stored_hands_free(3, recorded, Os::Mac),
            json!("Ctrl+Option+H")
        );
        // After the migration, the gestures are a choice and stay.
        let gestures = json!({"shortcut.handsFree": BUILT_IN_HANDS_FREE});
        assert_eq!(
            stored_hands_free(4, gestures, Os::Mac),
            json!(BUILT_IN_HANDS_FREE)
        );
    }

    #[test]
    fn the_gestures_stay_when_another_shortcut_holds_option_tab() {
        let values = json!({
            "shortcut.handsFree": BUILT_IN_HANDS_FREE,
            "shortcut.pasteLast": "Option+Tab",
        });
        assert_eq!(
            stored_hands_free(3, values, Os::Mac),
            json!(BUILT_IN_HANDS_FREE)
        );
    }
}
