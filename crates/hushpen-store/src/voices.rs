//! The voices the user made from a recording for NeuTTS, one folder each under `voices/`. A folder
//! holds the recording (`reference.wav`), what NeuTTS computed from it (`voice.mtv`), and
//! `voice.json`: the name, the words in the recording and their language. Nothing of it leaves
//! the computer, and deleting the folder deletes all of it.

use crate::{Error, Result};
use hushpen_core::neutts::{CLIP_FILE, INFO_FILE, Reference, VOICE_FILE};
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A folder that is being written. A crash leaves it behind; the next new voice removes it.
const NEW_PREFIX: &str = ".new-";
pub const MAX_NAME_CHARS: usize = 40;
const MAX_ID_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceEntry {
    /// The folder name: lowercase letters, digits, and dashes.
    pub id: String,
    pub name: String,
    /// When the voice was added, in Unix milliseconds.
    pub created_ms: u64,
    /// The length of the recording.
    pub duration_ms: u64,
    /// The words in the recording and their language.
    pub reference: Reference,
}

/// Why a name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    TooLong,
    /// Another voice has this name, whatever the case of its letters.
    Taken,
}

impl NameProblem {
    /// In words for the user.
    pub fn text(self) -> &'static str {
        match self {
            Self::Empty => "Give the voice a name.",
            Self::TooLong => "Use a name of at most 40 characters.",
            Self::Taken => "Another voice has this name.",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Library {
    dir: PathBuf,
}

/// A voice whose files are still being written into [`Draft::folder`]. Dropping it deletes them.
#[derive(Debug)]
pub struct Draft {
    folder: PathBuf,
    dest: PathBuf,
    entry: VoiceEntry,
}

impl Draft {
    /// Where the recording and the voice file go. `voice.json` is there already.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Puts the voice in the library once both files are there.
    pub fn finish(self) -> Result<VoiceEntry> {
        for file in [CLIP_FILE, VOICE_FILE] {
            if !self.folder.join(file).is_file() {
                return Err(Error::io(
                    format!("the new voice has no {file}"),
                    io::ErrorKind::NotFound.into(),
                ));
            }
        }
        fs::rename(&self.folder, &self.dest)
            .map_err(|e| Error::io("could not add the voice", e))?;
        Ok(self.entry.clone())
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        // After `finish` the folder has its new name, so nothing is there to delete.
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Library {
    /// The library in `dir`. Nothing is created until the first voice is added.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The folder of voice `id`, or `None` for an id that cannot name a folder of the library.
    pub fn folder(&self, id: &str) -> Option<PathBuf> {
        is_id(id).then(|| self.dir.join(id))
    }

    /// Every complete voice, oldest first.
    pub fn list(&self) -> Vec<VoiceEntry> {
        let Ok(folders) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut voices: Vec<VoiceEntry> = folders
            .filter_map(std::result::Result::ok)
            .filter_map(|folder| self.get(folder.file_name().to_str()?))
            .collect();
        voices.sort_by(|a, b| a.created_ms.cmp(&b.created_ms).then(a.id.cmp(&b.id)));
        voices
    }

    pub fn get(&self, id: &str) -> Option<VoiceEntry> {
        let folder = self.folder(id)?;
        if !folder.join(CLIP_FILE).is_file() || !folder.join(VOICE_FILE).is_file() {
            return None;
        }
        let info: Value = serde_json::from_slice(&fs::read(folder.join(INFO_FILE)).ok()?).ok()?;
        Some(VoiceEntry {
            id: id.to_owned(),
            name: info.get("name")?.as_str()?.to_owned(),
            created_ms: info.get("created_ms")?.as_u64()?,
            duration_ms: info.get("duration_ms")?.as_u64()?,
            reference: Reference::from_json(&info)?,
        })
    }

    /// `name` as it is kept: trimmed, with single spaces. `except` is the voice being renamed,
    /// whose own name is not taken.
    pub fn check_name(
        &self,
        name: &str,
        except: Option<&str>,
    ) -> std::result::Result<String, NameProblem> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(NameProblem::Empty);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(NameProblem::TooLong);
        }
        let taken = self.list().into_iter().any(|voice| {
            Some(voice.id.as_str()) != except && voice.name.to_lowercase() == name.to_lowercase()
        });
        if taken {
            return Err(NameProblem::Taken);
        }
        Ok(name)
    }

    /// Starts a voice. It shows in the list only after [`Draft::finish`].
    /// shortcut: one new voice at a time, since this removes every unfinished folder; give each
    /// its own lock if two can ever be made at once.
    pub fn begin(
        &self,
        name: &str,
        reference: Reference,
        duration_ms: u64,
        now_ms: u64,
    ) -> Result<Draft> {
        let name = self.check_name(name, None).map_err(invalid_name)?;
        fs::create_dir_all(&self.dir)
            .map_err(|e| Error::io(format!("could not create {}", self.dir.display()), e))?;
        self.sweep_unfinished();
        let id = self.free_id(now_ms);
        let draft = Draft {
            folder: self.dir.join(format!("{NEW_PREFIX}{id}")),
            dest: self.dir.join(&id),
            entry: VoiceEntry {
                id,
                name,
                created_ms: now_ms,
                duration_ms,
                reference,
            },
        };
        fs::create_dir(&draft.folder)
            .map_err(|e| Error::io(format!("could not write to {}", self.dir.display()), e))?;
        write_info(&draft.folder, &draft.entry)?;
        Ok(draft)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<VoiceEntry> {
        let mut entry = self.get(id).ok_or_else(|| missing(id))?;
        entry.name = self.check_name(name, Some(id)).map_err(invalid_name)?;
        write_info(&self.dir.join(id), &entry)?;
        Ok(entry)
    }

    /// Deletes the voice with its recording.
    pub fn delete(&self, id: &str) -> Result<()> {
        if self.get(id).is_none() {
            return Err(missing(id));
        }
        fs::remove_dir_all(self.dir.join(id)).map_err(|e| {
            Error::io(
                format!("could not delete the voice in {}", self.dir.display()),
                e,
            )
        })
    }

    /// A folder for a recording that is only being listened to. The caller deletes it; one that a
    /// crash leaves goes with the next new voice.
    pub fn scratch(&self, job: u64) -> Result<PathBuf> {
        let folder = self.dir.join(format!("{NEW_PREFIX}words-{job}"));
        fs::create_dir_all(&folder)
            .map_err(|e| Error::io(format!("could not write to {}", self.dir.display()), e))?;
        Ok(folder)
    }

    fn free_id(&self, now_ms: u64) -> String {
        (now_ms..)
            .map(|n| format!("v{n}"))
            .find(|id| !self.dir.join(id).exists())
            .unwrap_or_default()
    }

    fn sweep_unfinished(&self) {
        let Ok(folders) = fs::read_dir(&self.dir) else {
            return;
        };
        for folder in folders.filter_map(std::result::Result::ok) {
            if folder.file_name().to_string_lossy().starts_with(NEW_PREFIX) {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }
}

/// Whether `id` can be a folder name of the library, so an id from outside never names a path
/// elsewhere.
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}

fn write_info(folder: &Path, entry: &VoiceEntry) -> Result<()> {
    let info = json!({
        "name": entry.name,
        "created_ms": entry.created_ms,
        "duration_ms": entry.duration_ms,
        "transcript": entry.reference.transcript,
        "language": entry.reference.language,
    });
    crate::atomic::write(&folder.join(INFO_FILE), info.to_string().as_bytes())
}

fn invalid_name(problem: NameProblem) -> Error {
    Error::io(problem.text(), io::ErrorKind::InvalidInput.into())
}

fn missing(id: &str) -> Error {
    Error::io(
        format!("there is no voice `{id}`"),
        io::ErrorKind::NotFound.into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> Reference {
        Reference::new("The bus was late again.", "en").unwrap()
    }

    fn add(library: &Library, name: &str, now_ms: u64) -> Result<VoiceEntry> {
        let draft = library.begin(name, reference(), 6_000, now_ms)?;
        fs::write(draft.folder().join(CLIP_FILE), b"clip").unwrap();
        fs::write(draft.folder().join(VOICE_FILE), b"voice").unwrap();
        draft.finish()
    }

    #[test]
    fn an_added_voice_lists_with_its_words_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path().join("voices"));
        assert!(library.list().is_empty(), "no folder yet");
        let anna = add(&library, "  Anna   Lee ", 2_000).unwrap();
        let ben = add(&library, "Ben", 1_000).unwrap();
        assert_eq!(anna.name, "Anna Lee");
        assert_eq!(anna.reference, reference());
        assert_eq!(library.list(), [ben, anna.clone()]);
        let folder = library.folder(&anna.id).unwrap();
        assert_eq!(fs::read(folder.join(VOICE_FILE)).unwrap(), b"voice");
    }

    #[test]
    fn two_voices_added_in_the_same_millisecond_get_their_own_folders() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path());
        let first = add(&library, "One", 5).unwrap();
        let second = add(&library, "Two", 5).unwrap();
        assert_ne!(first.id, second.id);
        assert!(is_id(&first.id) && is_id(&second.id));
        assert_eq!(library.list().len(), 2);
    }

    #[test]
    fn names_are_trimmed_unique_and_short() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path());
        let one = add(&library, "My voice", 1).unwrap();
        assert_eq!(library.check_name("  ", None), Err(NameProblem::Empty));
        assert_eq!(
            library.check_name(&"x".repeat(MAX_NAME_CHARS + 1), None),
            Err(NameProblem::TooLong)
        );
        assert_eq!(
            library.check_name("my  VOICE", None),
            Err(NameProblem::Taken)
        );
        assert_eq!(
            library.check_name("MY VOICE", Some(&one.id)),
            Ok("MY VOICE".to_owned()),
            "a voice may keep its own name in another case"
        );
        assert!(add(&library, "my voice", 2).is_err());
        assert_eq!(library.list().len(), 1);
    }

    #[test]
    fn rename_and_delete_change_only_that_voice() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path());
        let anna = add(&library, "Anna", 1).unwrap();
        let ben = add(&library, "Ben", 2).unwrap();
        let renamed = library.rename(&anna.id, "Anne").unwrap();
        assert_eq!(library.get(&anna.id), Some(renamed.clone()));
        assert_eq!(
            (renamed.name.as_str(), renamed.reference),
            ("Anne", reference())
        );
        assert!(library.rename(&anna.id, "ben").is_err());
        library.delete(&anna.id).unwrap();
        assert!(!dir.path().join(&anna.id).exists());
        assert_eq!(library.list(), [ben]);
        assert!(library.delete(&anna.id).is_err());
        assert!(library.rename("gone", "X").is_err());
    }

    #[test]
    fn a_failed_or_unfinished_voice_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path());
        let draft = library.begin("Anna", reference(), 6_000, 1).unwrap();
        fs::write(draft.folder().join(CLIP_FILE), b"clip").unwrap();
        assert!(library.list().is_empty(), "it is not complete");
        assert!(draft.finish().is_err(), "it has no voice file");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        // A crash in the middle of a new voice.
        fs::create_dir(dir.path().join(".new-v1")).unwrap();
        fs::write(dir.path().join(".new-v1").join(CLIP_FILE), b"a").unwrap();
        assert!(library.list().is_empty());
        add(&library, "Ben", 2).unwrap();
        assert!(!dir.path().join(".new-v1").exists());
    }

    #[test]
    fn an_id_from_outside_never_names_a_path_out_of_the_library() {
        let library = Library::new("/data/voices");
        let long = "a".repeat(40);
        for bad in ["", "..", "../x", "a/b", "A1", "-x", ".new-v1", &long] {
            assert!(library.folder(bad).is_none(), "{bad:?}");
        }
        assert_eq!(
            library.folder("v12").unwrap(),
            Path::new("/data/voices/v12")
        );
    }
}
