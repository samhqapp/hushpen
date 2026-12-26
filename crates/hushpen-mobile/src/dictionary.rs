use crate::{MobileError, lock};
use hushpen_core::dictionary::{self, Entry};
use hushpen_store::db::Database;
use hushpen_store::dictionary as store;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DictionaryEntry {
    pub id: i64,
    pub phrase: String,
    pub heard_as: Option<String>,
}

impl From<Entry> for DictionaryEntry {
    fn from(entry: Entry) -> Self {
        Self {
            id: entry.id,
            phrase: entry.phrase,
            heard_as: entry.heard_as,
        }
    }
}

#[derive(uniffi::Object)]
pub struct Dictionary {
    db: Mutex<Database>,
}

fn refused(error: store::DictionaryError) -> MobileError {
    match error {
        store::DictionaryError::Store(error) => MobileError::failed(error),
        error => MobileError::invalid(error),
    }
}

#[uniffi::export]
impl Dictionary {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        let db = Database::open(&data.join("history/history.db")).map_err(MobileError::failed)?;
        Ok(Arc::new(Self { db: Mutex::new(db) }))
    }

    pub fn list(&self) -> Result<Vec<DictionaryEntry>, MobileError> {
        Ok(self.entries()?.into_iter().map(Into::into).collect())
    }

    pub fn add(
        &self,
        phrase: String,
        heard_as: Option<String>,
    ) -> Result<DictionaryEntry, MobileError> {
        store::add(&lock(&self.db), &phrase, heard_as.as_deref())
            .map(Into::into)
            .map_err(refused)
    }

    pub fn update(
        &self,
        id: i64,
        phrase: String,
        heard_as: Option<String>,
    ) -> Result<DictionaryEntry, MobileError> {
        store::update(&lock(&self.db), id, &phrase, heard_as.as_deref())
            .map(Into::into)
            .map_err(refused)
    }

    pub fn delete(&self, id: i64) -> Result<(), MobileError> {
        store::delete(&lock(&self.db), id).map_err(refused)
    }

    pub fn apply(&self, text: String) -> String {
        match self.entries() {
            Ok(entries) => dictionary::apply(&text, &entries),
            Err(_) => text,
        }
    }

    pub fn prompt(&self, model_id: String) -> Option<String> {
        dictionary::prompt_for_model(&model_id, &self.entries().ok()?)
    }

    pub fn snippet(&self, text: String) -> Option<String> {
        if !dictionary::is_snippet_command(&text) {
            return None;
        }
        dictionary::snippet(&text, &self.entries().ok()?)
    }

    pub fn cleanup_words(&self) -> Result<Vec<String>, MobileError> {
        Ok(self
            .entries()?
            .into_iter()
            .filter(|entry| !entry.is_snippet())
            .map(|entry| entry.phrase)
            .collect())
    }
}

impl Dictionary {
    fn entries(&self) -> Result<Vec<Entry>, MobileError> {
        store::list(&lock(&self.db)).map_err(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_snippet_is_local_and_can_be_edited_and_removed() {
        let folder = tempfile::tempdir().unwrap();
        let dictionary = Dictionary::new(folder.path().to_string_lossy().into_owned()).unwrap();
        let trigger = "snippet signature";
        let entry = dictionary
            .add("Kind regards, Sam".into(), Some(trigger.into()))
            .unwrap();
        assert_eq!(
            dictionary.snippet(trigger.into()).as_deref(),
            Some("Kind regards, Sam")
        );
        assert!(dictionary.cleanup_words().unwrap().is_empty());
        assert!(dictionary.prompt("base".into()).is_none());
        dictionary
            .update(entry.id, "Thanks".into(), Some(trigger.into()))
            .unwrap();
        assert_eq!(
            dictionary.snippet(trigger.into()).as_deref(),
            Some("Thanks")
        );
        dictionary.delete(entry.id).unwrap();
        assert_eq!(dictionary.snippet(trigger.into()), None);
    }

    #[test]
    fn words_are_kept_checked_applied_and_given_to_models_that_take_a_prompt() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_string_lossy().into_owned();
        let dictionary = Dictionary::new(root.clone()).unwrap();
        let hushpen = dictionary
            .add(" Hushpen ".into(), Some("hush pen".into()))
            .unwrap();
        assert_eq!(
            (hushpen.phrase.as_str(), hushpen.heard_as.as_deref()),
            ("Hushpen", Some("hush pen"))
        );
        let word = dictionary
            .add("Gurugram".into(), Some("  ".into()))
            .unwrap();
        assert_eq!(word.heard_as, None);
        assert!(matches!(
            dictionary.add("hushpen".into(), None),
            Err(MobileError::InvalidInput { .. })
        ));
        assert!(dictionary.add(" ".into(), None).is_err());
        assert_eq!(
            dictionary.apply("I use Hush  Pen daily".into()),
            "I use Hushpen daily"
        );
        assert_eq!(
            dictionary.prompt("base-q5_1".into()).as_deref(),
            Some("Hushpen, Gurugram")
        );
        assert_eq!(dictionary.prompt("parakeet-v3-q4_k".into()), None);
        let changed = dictionary
            .update(word.id, "Gurgaon".into(), Some("gurugram".into()))
            .unwrap();
        assert_eq!(changed.id, word.id);
        dictionary.delete(hushpen.id).unwrap();
        assert!(dictionary.delete(hushpen.id).is_err());
        assert!(dictionary.update(hushpen.id, "x".into(), None).is_err());
        drop(dictionary);
        let reopened = Dictionary::new(root).unwrap();
        assert_eq!(reopened.list().unwrap(), [changed]);
        assert_eq!(reopened.apply("in gurugram".into()), "in Gurgaon");
        assert!(Dictionary::new("relative".into()).is_err());
    }
}
